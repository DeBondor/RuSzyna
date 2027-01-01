// SPDX-License-Identifier: MPL-2.0
//! The wheel of the mouse over a control of the cab: away from the player is more, on or up, towards them is less, off or down.
//!
//! In the original the wheel is the master controller wherever the pointer is. So it stays beside the controls.

use crate::cab::CabState;
use crate::command::{Command, Response};

/// What a notch does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Notch {
    /// A press, let go at once where the command goes on until then.
    Press(Command),
    /// Another position of a handle.
    Set(Command, f64),
}

/// A handle moves by this share of its way.
const STEP: f64 = 0.05;
/// The independent and the dynamic brake have ten steps.
const TENTH: f64 = 0.1;

/// The two commands which move a control bit by bit, for one which is dragged: more, less.
pub fn steps_of(command: Command) -> Option<[Command; 2]> {
    use Command as C;
    Some(match command {
        C::JointControllerSet | C::MasterControllerSet => {
            [C::MasterControllerIncrease, C::MasterControllerDecrease]
        }
        C::SecondControllerSet => [C::SecondControllerIncrease, C::SecondControllerDecrease],
        C::TrainBrakeSet => [C::TrainBrakeIncrease, C::TrainBrakeDecrease],
        C::IndependentBrakeSet => [C::IndependentBrakeIncrease, C::IndependentBrakeDecrease],
        C::DynamicBrakeControllerSet => [
            C::DynamicBrakeControllerIncrease,
            C::DynamicBrakeControllerDecrease,
        ],
        _ => return None,
    })
}

/// The commands which switch on and off what a command toggles, where there are such.
fn switched(command: Command) -> Option<[Command; 2]> {
    let name = command.name();
    let of = |word: &str| Command::from_name(&name.replacen("toggle", word, 1));
    [("enable", "disable"), ("open", "close")]
        .into_iter()
        .filter(|_| name.contains("toggle"))
        .find_map(|(on, off)| Some([of(on)?, of(off)?]))
}

/// The command turns the knob of the reducer of a wiper up.
fn is_reducer(command: Command) -> bool {
    (Command::Wiper1ReducerIncrease.id()..=Command::Wiper4ReducerIncrease.id()).contains(&command.id())
}

/// What a notch away from the player (`up`) or towards them does on a control with these commands of the mouse buttons.
pub(crate) fn notch(controls: [Option<Command>; 2], up: bool, cab: &CabState) -> Option<Notch> {
    use Command as C;
    let [left, right] = controls;
    let left = left?;
    let choose = |[more, less]: [Command; 2]| if up { more } else { less };
    let moved = |position: f64, step: f64| {
        let step = if up { step } else { -step };
        // in whole steps, so that ten of them there and back end where they began
        (((position + step) / step.abs()).round() * step.abs()).clamp(0.0, 1.0)
    };
    match left {
        C::TrainBrakeSet => return Some(Notch::Set(left, moved(cab.train_brake, STEP))),
        C::IndependentBrakeSet => return Some(Notch::Set(left, moved(cab.independent_brake, TENTH))),
        C::DynamicBrakeControllerSet => return Some(Notch::Set(left, moved(cab.dynamic_brake, TENTH))),
        _ => {}
    }
    if let Some(steps) = steps_of(left) {
        return Some(Notch::Press(choose(steps)));
    }
    if let Some(index) = left.universal_index() {
        let universal = cab
            .universals
            .get(usize::from(index))
            .copied()
            .unwrap_or_default();
        if universal.drag != crate::drag::DragDirection::None {
            let (_, set) = Command::universal(index)?;
            return Some(Notch::Set(set, moved(universal.position, TENTH)));
        }
        // one which is there already stays there
        let is_on = universal.position > 0.5;
        return (is_on != up).then_some(Notch::Press(left));
    }
    if is_reducer(left)
        && let Some((knob, set)) = cab.of_wiper(left)
    {
        // held it turns in three seconds, which a notch is too short for
        return Some(Notch::Set(set, moved(knob.position, TENTH)));
    }
    if let Some(right) = right {
        return Some(Notch::Press(choose([left, right])));
    }
    if let Some(pair) = switched(left) {
        return Some(Notch::Press(choose(pair)));
    }
    // a button, or a switch which only knows to change over
    (up && left.info().response != Response::Value).then_some(Notch::Press(left))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cab::UniversalControl;
    use crate::cab_controls::{cab_control, cab_control_names};
    use crate::drag::DragDirection;

    fn on(name: &str, up: bool, cab: &CabState) -> Option<Notch> {
        notch(cab_control(name).expect("a control"), up, cab)
    }

    #[test]
    fn each_kind_of_control_turns_its_way() {
        use Command as C;
        let mut cab = CabState {
            independent_brake: 0.3,
            universals: vec![UniversalControl::default(); 2],
            ..CabState::default()
        };
        cab.universals[1] = UniversalControl {
            drag: DragDirection::Up,
            position: 0.95,
        };
        cab.wiper_reducers[2].position = 0.8;
        let press = |command| Some(Notch::Press(command));
        assert_eq!(on("mainctrl", true, &cab), press(C::MasterControllerIncrease));
        assert_eq!(on("scndctrl", false, &cab), press(C::SecondControllerDecrease));
        assert_eq!(on("dirkey", false, &cab), press(C::ReverserDecrease));
        assert_eq!(on("battery_sw", true, &cab), press(C::BatteryEnable));
        assert_eq!(on("battery_sw", false, &cab), press(C::BatteryDisable));
        assert_eq!(on("door_left_sw", true, &cab), press(C::DoorOpenLeft));
        assert_eq!(on("horn_bt", false, &cab), press(C::HornLowActivate));
        assert_eq!(on("security_reset_bt", true, &cab), press(C::AlerterAcknowledge));
        assert_eq!(on("security_reset_bt", false, &cab), None);
        assert_eq!(on("universal0", true, &cab), press(C::GenericToggle0));
        assert_eq!(on("universal0", false, &cab), None, "it is off");
        assert_eq!(
            on("universal1", true, &cab),
            Some(Notch::Set(C::GenericSet1, 1.0))
        );
        assert_eq!(
            on("localbrake", true, &cab),
            Some(Notch::Set(C::IndependentBrakeSet, 0.4))
        );
        let Some(Notch::Set(C::Wiper3ReducerSet, setting)) = on("wiper3reducer", false, &cab) else {
            panic!("a notch turns the knob");
        };
        assert!((setting - 0.7).abs() < 1e-9);
        assert_eq!(on("wiper3drive", true, &cab), press(C::Wiper3Handle));
        assert_eq!(
            on("brakectrl", false, &cab),
            Some(Notch::Set(C::TrainBrakeSet, 0.0))
        );
    }

    #[test]
    fn a_notch_up_works_every_control() {
        for name in cab_control_names() {
            assert!(on(name, true, &CabState::default()).is_some(), "{name}");
        }
    }
}
