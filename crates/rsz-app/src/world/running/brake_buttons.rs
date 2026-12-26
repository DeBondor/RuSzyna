// SPDX-License-Identifier: MPL-2.0
//! The brake buttons a vehicle gives a meaning of its own: what each does here, and what whoever presses it has to know. The original calls
//! all of them by a number.

use rsz_brakes::UniversalButtons;
use rsz_launcher_core::text::Message;
use rsz_physics::state::VehicleState;
use rsz_vehicle_def::cab::Control;
use rsz_vehicle_def::fiz::Brakes;

use crate::text::{say, say_with};

/// What a button does, by the number in the definition. Nothing for a control which isn't one of these, or does several things.
fn action(control: Control, config: &Brakes) -> Option<UniversalButtons> {
    let number = match control {
        Control::UniversalBrake1Button => 0,
        Control::UniversalBrake2Button => 1,
        Control::UniversalBrake3Button => 2,
        _ => return None,
    };
    let bits = config.universal_buttons.get(number)?.cast_unsigned();
    let all = [
        UniversalButtons::RELEASE,
        UniversalButtons::UNLOCK_PIPE,
        UniversalButtons::HIGH_PRESSURE,
        UniversalButtons::OVERLOAD,
        UniversalButtons::ANTI_SLIP_BRAKE,
    ];
    all.into_iter().find(|action| action.bits() == bits)
}

/// A pressure as it is read off a gauge.
fn bar(pressure: f64, polish: bool) -> String {
    let text = format!("{pressure:.1}");
    if polish { text.replace('.', ",") } else { text }
}

/// The name of a brake button in a vehicle, and what stands in its way or how long it is to be held.
pub fn words(control: Control, config: &Brakes, state: &VehicleState) -> Option<(Message, Option<Message>)> {
    let action = action(control, config)?;
    let name = if action == UniversalButtons::RELEASE {
        "brake_button.release"
    } else if action == UniversalButtons::UNLOCK_PIPE {
        "brake_button.unlock"
    } else if action == UniversalButtons::HIGH_PRESSURE {
        "brake_button.high_pressure"
    } else if action == UniversalButtons::OVERLOAD {
        "brake_button.overcharge"
    } else {
        "brake_button.anti_slip"
    };
    let brakes = &state.air.brakes;
    let hint = (action == UniversalButtons::UNLOCK_PIPE).then(|| {
        if !brakes.pipe_lock.locked {
            return say("brake_button.not_locked");
        }
        if config.emergency_cuts_off_handle && brakes.emergency_valve.flow > 0.0 {
            return say("brake_button.emergency");
        }
        let of = |polish| {
            let now = bar(state.air.brake_pipe.pressure, polish);
            let wanted = bar(config.pipe_lock.off_pressure, polish);
            say_with("brake_button.locked", &[("now", &now), ("wanted", &wanted)])
        };
        Message {
            en: of(false).en,
            ..of(true)
        }
    });
    Some((say(name), hint))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_button_is_called_by_what_it_does_in_the_vehicle() {
        let config = Brakes {
            universal_buttons: [2, 4, 3],
            ..Brakes::default()
        };
        let of = |control| action(control, &config);
        assert_eq!(
            of(Control::UniversalBrake1Button),
            Some(UniversalButtons::UNLOCK_PIPE)
        );
        assert_eq!(
            of(Control::UniversalBrake2Button),
            Some(UniversalButtons::HIGH_PRESSURE)
        );
        assert_eq!(of(Control::UniversalBrake3Button), None, "it does two things");
        assert_eq!(of(Control::BrakeCtrl), None);
        assert_eq!((bar(4.34, true), bar(4.34, false)), ("4,3".into(), "4.3".into()));
    }
}
