// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/fieldshunting.h, vehicle/fieldshunting.cpp,
// physics/components/fieldshuntbutton.h, physics/components/controllers.cpp (fieldShuntButtonCloses, FieldShuntButtonStep)
//! Who shunts the field of the motors of a diesel-electric locomotive.

use rsz_vehicle_def::fiz::AutoRelay;
use serde::{Deserialize, Serialize};

use crate::definition::VehicleDefinition;
use crate::diesel::generator::RAISE_SPEED_BAND;
use crate::diesel::rows;
use crate::state::VehicleState;

/// Having taken the controller back for the button, the driver goes on with it down to this share of the speed he began at: the
/// train slows down while the engine runs down, and held to the full speed he would notch up and begin again for ever (`speedKept`).
const SPEED_KEPT: f64 = 0.9;
/// The current relay having taken back the field he shunted, he begins again only from this share of the speed: at the speed itself
/// the shunted motors take nearly the current the relay picks up at (`speedAgain`).
const SPEED_AGAIN: f64 = 1.1;

/// Who sets the field shunting (`fieldshunting::control`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FieldShunting {
    /// The driver, with the second controller.
    Manual,
    /// The shunting relays of the definition.
    Automatic,
    /// Nobody: it is switched off, the field stays full.
    Off,
}

/// Whether the cab has the switch which lets the relays shunt the field, as those of the SU45 and the SP45: an optional
/// automatic relay with `FieldShuntSwitch` (`fieldshunting::has_switch`).
pub fn has_switch(definition: &VehicleDefinition) -> bool {
    let control = &definition.fiz.control;
    control.auto_relay == AutoRelay::Optional && control.field_shunt_switch
}

/// Who shunts the field now (`fieldshunting::diesel_electric`): with the automatic relay on, the relays; with a switch of the
/// field shunting which is off, nobody; the driver of any other, one with an optional relay and no such switch included.
pub fn of_diesel_electric(definition: &VehicleDefinition, state: &VehicleState) -> FieldShunting {
    if state.controllers.auto_relay {
        FieldShunting::Automatic
    } else if has_switch(definition) {
        FieldShunting::Off
    } else {
        FieldShunting::Manual
    }
}

/// The driver's button of the field shunting, which closes the contactors only on some positions of the master controller and with
/// their current relay released, as on the SM42 (`FieldShuntButton`). The contactors then hold themselves on any position, until
/// the relay picks up. It isn't in REF but in the newer MaSzyna (pull request 1157).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShuntButton {
    /// The first position on which it works.
    pub first: i32,
    /// The last one.
    pub last: i32,
}

impl ShuntButton {
    /// The button of a vehicle, `None` for one without it. Relays which shunt the field, or a master controller which does, leave
    /// no part to a button, and one whose last position comes before its first isn't one (`completeFieldShuntButton`).
    pub fn of(definition: &VehicleDefinition) -> Option<Self> {
        let control = &definition.fiz.control;
        let button = Self {
            first: control.shunt_button_first,
            last: control.shunt_button_last,
        };
        let driver_shunts = control.auto_relay == AutoRelay::None && !control.coupled;
        (button.first > 0 && button.last >= button.first && driver_shunts).then_some(button)
    }

    /// It closes the contactors on this position of the master controller, with the current relay picked up or not (`Closes`).
    pub fn closes(self, position: i32, relay_blocked: bool) -> bool {
        !relay_blocked && (self.first..=self.last).contains(&position)
    }
}

/// Whether the second controller moved up closes the contactors of the shunting: always, without the button (`fieldShuntButtonCloses`).
pub fn button_closes(definition: &VehicleDefinition, state: &VehicleState) -> bool {
    let controllers = &state.controllers;
    ShuntButton::of(definition).is_none_or(|button| {
        controllers.second == 0
            && !controllers.disconnector.on
            && button.closes(controllers.main, state.traction.shunt_current_relay.blocked)
    })
}

/// What a driver keeps of the button from one look to the next (`Attempt`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attempt {
    /// He took the controller back to a position of the button, to press it.
    pub begun: bool,
    /// The field was shunted as he left the controls.
    pub shunted: bool,
    /// The current relay took back the field he had shunted.
    pub refused: bool,
}

impl Attempt {
    /// He looks before he acts: the field he left shunted is full again with the line contactors still closed, so the relay took it
    /// back. With the contactors open it is full anyway, and he starts anew (`Look`).
    pub fn look(&mut self, shunted: bool, contactors_closed: bool) {
        if !contactors_closed {
            self.refused = false;
        } else if self.shunted && !shunted {
            self.refused = true;
        }
        self.shunted = shunted;
    }

    /// The field as he leaves the controls, what he took off himself with it (`Leave`).
    pub fn leave(&mut self, shunted: bool) {
        self.shunted = shunted;
    }
}

/// What a driver who notches up does about the button next (`FieldShuntButton::Step`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonStep {
    /// Nothing: he notches up.
    None,
    /// The master controller back to the last position of the button, this one.
    NotchBack(i32),
    /// On a position of the button he waits until the engine is down to its revolutions.
    Wait,
    /// He presses it.
    Press,
}

/// What comes next of the button (`FieldShuntButtonStep`).
pub fn button_step(definition: &VehicleDefinition, state: &VehicleState, attempt: Attempt) -> ButtonStep {
    let Some(button) = ShuntButton::of(definition) else {
        return ButtonStep::None;
    };
    let fiz = &definition.fiz;
    let controllers = &state.controllers;
    let relay = fiz.series.shunt_relays.first();
    let speed_of_relay = relay.map_or(0.0, |relay| relay.up);
    if controllers.second > 0
        || fiz.control.second_positions <= 0
        || controllers.shunt_mode
        || controllers.disconnector.on
        || !state.traction.main.contactors.closed
        || state.traction.shunt_current_relay.blocked
        || speed_of_relay <= 0.0
    {
        return ButtonStep::None;
    }
    let share = if attempt.refused { SPEED_AGAIN } else { 1.0 };
    let (shunting_speed, speed) = (share * speed_of_relay, state.body.speed.abs());
    let position = controllers.main;
    if position > button.last {
        // back only from the last position, once he can't notch further
        return if position == fiz.control.main_positions && speed >= shunting_speed {
            ButtonStep::NotchBack(button.last)
        } else {
            ButtonStep::None
        };
    }
    let kept = if attempt.begun { SPEED_KEPT } else { 1.0 };
    if position < button.first || speed < kept * shunting_speed {
        return ButtonStep::None;
    }
    // with the engine still at the revolutions of a higher position the generator gives more than the voltage of this one, and the
    // motors shunted then would take the current the relay picks up at
    let engine = 60.0 * state.traction.revolutions;
    if engine <= rows::generator(definition, state, position).rpm + RAISE_SPEED_BAND {
        ButtonStep::Press
    } else {
        ButtonStep::Wait
    }
}

#[cfg(test)]
mod tests {
    use rsz_vehicle_def::fiz::{EngineKind, FizDef, GeneratorPosition, ShuntRelay};

    use super::*;
    use crate::rig::Rig;

    /// What of `docs/sm42_v1/sm42.fiz` the button goes by: eleven positions, the button on 6 and 7, the shunting from 33 km/h.
    fn sm42(fiz: &mut FizDef) {
        fiz.engine.kind = EngineKind::DieselElectric;
        fiz.control.main_positions = 11;
        fiz.control.second_positions = 1;
        (fiz.control.shunt_button_first, fiz.control.shunt_button_last) = (6, 7);
        fiz.series.shunt_relays = vec![ShuntRelay { up: 33.0, down: 0.0 }];
        let rpm = |position: i32| match position {
            7 => 712.0,
            11 => 1000.0,
            _ => 496.0 + 30.0 * f64::from(position),
        };
        fiz.diesel_electric.positions = (0..=11)
            .map(|position| GeneratorPosition {
                rpm: rpm(position),
                ..GeneratorPosition::default()
            })
            .collect();
    }

    #[test]
    fn the_button_works_on_its_positions_with_the_relay_released() {
        let button = ShuntButton { first: 6, last: 7 };
        for (position, blocked, closes) in [
            (6, false, true),
            (7, false, true),
            (5, false, false),
            (8, false, false),
            (6, true, false),
        ] {
            assert_eq!(button.closes(position, blocked), closes, "{position} {blocked}");
        }
        // what the definition has to have with it
        let of = |change: fn(&mut FizDef)| {
            let mut rig = Rig::new();
            let id = rig.add_with("engine", |fiz| {
                sm42(fiz);
                change(fiz);
            });
            ShuntButton::of(rig.vehicle_mut(id).parts().0)
        };
        assert_eq!(of(|_| {}), Some(button));
        assert_eq!(of(|fiz| fiz.control.shunt_button_last = 5), None);
        assert_eq!(of(|fiz| fiz.control.shunt_button_first = 0), None);
        assert_eq!(of(|fiz| fiz.control.auto_relay = AutoRelay::Always), None);
        assert_eq!(of(|fiz| fiz.control.coupled = true), None);
    }

    #[test]
    fn the_contactors_close_by_the_button_or_without_it_always() {
        for (first, main, second, disconnected, blocked, closes) in [
            (6, 6, 0, false, false, true),
            (6, 11, 0, false, false, false),
            (6, 7, 1, false, false, false),
            (6, 7, 0, true, false, false),
            (6, 7, 0, false, true, false),
            (0, 11, 1, true, true, true),
        ] {
            let mut rig = Rig::new();
            let id = rig.add_with("engine", |fiz| {
                sm42(fiz);
                fiz.control.shunt_button_first = first;
            });
            let (definition, state) = rig.vehicle_mut(id).parts();
            (state.controllers.main, state.controllers.second) = (main, second);
            state.controllers.disconnector.on = disconnected;
            state.traction.shunt_current_relay.blocked = blocked;
            assert_eq!(
                button_closes(definition, state),
                closes,
                "{first} {main} {second} {disconnected} {blocked}"
            );
        }
    }

    // tests/unit/test_sm42.cpp
    #[test]
    fn the_steps_of_the_driver_go_by_the_position_the_speed_and_the_engine() {
        use ButtonStep::{None as Nothing, NotchBack, Press, Wait};
        let mut rig = Rig::new();
        let id = rig.add_with("engine", sm42);
        let (definition, state) = rig.vehicle_mut(id).parts();
        state.traction.main.contactors.closed = true;
        let mut step = |main: i32, speed: f64, rpm: f64, begun: bool, refused: bool| {
            state.controllers.main = main;
            state.body.speed = speed;
            state.traction.revolutions = rpm / 60.0;
            let attempt = Attempt {
                begun,
                refused,
                shunted: false,
            };
            button_step(definition, state, attempt)
        };
        for (main, speed, rpm, begun, refused, next) in [
            (5, 40.0, 600.0, false, false, Nothing),
            (6, 40.0, 600.0, false, false, Press),
            // between the positions of the button and the last one he notches on
            (9, 40.0, 800.0, false, false, Nothing),
            (11, 40.0, 1000.0, false, false, NotchBack(7)),
            (11, 30.0, 1000.0, false, false, Nothing),
            // back on 7 the engine runs down first, and the train slows down meanwhile
            (7, 32.0, 1000.0, true, false, Wait),
            (7, 32.0, 1000.0, false, false, Nothing),
            (7, 30.0, 732.0, true, false, Press),
            (7, 30.0, 732.5, true, false, Wait),
            (7, 29.0, 712.0, true, false, Nothing),
            (11, 32.0, 1000.0, true, false, Nothing),
            // the relay took the field back: from 36.3 km/h, and having begun down to 32.7
            (11, 35.0, 1000.0, false, false, NotchBack(7)),
            (11, 35.0, 1000.0, false, true, Nothing),
            (11, 37.0, 1000.0, false, true, NotchBack(7)),
            (7, 33.0, 712.0, true, true, Press),
            (7, 32.0, 712.0, true, true, Nothing),
            (7, 32.0, 712.0, true, false, Press),
        ] {
            assert_eq!(
                step(main, speed, rpm, begun, refused),
                next,
                "{main} {speed} {rpm}"
            );
        }
    }

    #[test]
    fn there_is_no_step_where_the_button_would_do_nothing() {
        let step = |change: fn(&mut VehicleState), stock: fn(&mut FizDef)| {
            let mut rig = Rig::new();
            let id = rig.add_with("engine", |fiz| {
                sm42(fiz);
                stock(fiz);
            });
            let (definition, state) = rig.vehicle_mut(id).parts();
            state.traction.main.contactors.closed = true;
            state.controllers.main = 7;
            state.body.speed = 40.0;
            change(state);
            button_step(definition, state, Attempt::default())
        };
        assert_eq!(step(|_| {}, |_| {}), ButtonStep::Press);
        let states: [fn(&mut VehicleState); 5] = [
            |state| state.controllers.second = 1,
            |state| state.controllers.shunt_mode = true,
            |state| state.controllers.disconnector.on = true,
            |state| state.traction.main.contactors.closed = false,
            |state| state.traction.shunt_current_relay.blocked = true,
        ];
        for (number, change) in states.into_iter().enumerate() {
            assert_eq!(step(change, |_| {}), ButtonStep::None, "{number}");
        }
        assert_eq!(
            step(|_| {}, |fiz| fiz.control.second_positions = 0),
            ButtonStep::None
        );
        assert_eq!(
            step(|_| {}, |fiz| fiz.series.shunt_relays.clear()),
            ButtonStep::None
        );
        assert_eq!(
            step(|_| {}, |fiz| fiz.control.shunt_button_first = 0),
            ButtonStep::None
        );
    }

    #[test]
    fn a_field_put_back_by_the_relay_is_a_refusal_and_one_he_took_off_himself_isnt() {
        let mut attempt = Attempt::default();
        // he left the field shunted and finds it full, the line contactors closed: the relay
        attempt.leave(true);
        attempt.look(false, true);
        assert!(attempt.refused);
        // it stays so while he drives on with the full field
        attempt.leave(false);
        attempt.look(false, true);
        assert!(attempt.refused);
        // the line contactors open: he starts anew
        attempt.look(false, false);
        assert!(!attempt.refused);
        attempt.leave(true);
        attempt.look(true, true);
        attempt.leave(false);
        attempt.look(false, true);
        assert!(!attempt.refused, "he took it off himself");
        attempt.leave(true);
        attempt.look(false, false);
        assert!(!attempt.refused, "it went with the line contactors");
    }

    // tests/unit/test_field_shunting.cpp
    #[test]
    fn the_switch_is_there_for_an_optional_relay_with_its_key() {
        use FieldShunting::{Automatic, Manual, Off};
        for (auto_relay, switch, relay_on, has, who) in [
            (AutoRelay::None, false, false, false, Manual),
            (AutoRelay::None, true, false, false, Manual),
            (AutoRelay::Always, false, true, false, Automatic),
            (AutoRelay::Always, true, true, false, Automatic),
            (AutoRelay::Optional, false, false, false, Manual),
            (AutoRelay::Optional, false, true, false, Automatic),
            (AutoRelay::Optional, true, false, true, Off),
            (AutoRelay::Optional, true, true, true, Automatic),
        ] {
            let mut rig = Rig::new();
            let id = rig.add_with("engine", |fiz| {
                fiz.control.auto_relay = auto_relay;
                fiz.control.field_shunt_switch = switch;
            });
            let (definition, state) = rig.vehicle_mut(id).parts();
            state.controllers.auto_relay = relay_on;
            assert_eq!(has_switch(definition), has);
            assert_eq!(
                of_diesel_electric(definition, state),
                who,
                "{auto_relay:?} {switch} {relay_on}"
            );
        }
    }
}
