// SPDX-License-Identifier: MPL-2.0
//! What a screen may do. Its script comes from a stranger, so a command it gives by name is looked up in one list: whatever has a place
//! in the cab the screen is in, and nothing which acts on the session, on files, on the player or on other trains.

use rsz_input::{Command, Group, InputEvent, Phase, Target};

/// Commands of a vehicle which reach farther than its own train, or do what no device of a cab does.
const FORBIDDEN: [Command; 9] = [
    // stops every train around
    Command::RadioStopSend,
    // who drives goes to another cab
    Command::CabChangeForward,
    Command::CabChangeBackward,
    // done by hand outside, with the vehicle which stands nearest
    Command::NearestCarCouplingIncrease,
    Command::NearestCarCouplingDisconnect,
    Command::NearestCarCouplerAdapterAttach,
    Command::NearestCarCouplerAdapterRemove,
    // the calls set off events of the scenery
    Command::RadioCall1Send,
    Command::RadioCall3Send,
];

/// Whether a screen may give a command.
pub fn is_permitted(command: Command) -> bool {
    let info = command.info();
    info.target == Target::Vehicle
        && !matches!(
            info.group,
            Group::Debug | Group::View | Group::Walking | Group::Game
        )
        && !FORBIDDEN.contains(&command)
}

/// The command of a name a script gave, as the player's own. An error says why it isn't done.
pub fn of_screen(name: &str, parameters: [i32; 2]) -> Result<InputEvent, &'static str> {
    let command = Command::from_name(name).ok_or("there is no such command")?;
    if !is_permitted(command) {
        return Err("a screen may not give it");
    }
    Ok(InputEvent {
        value: parameters.map(f64::from),
        ..InputEvent::new(command, Phase::Press)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screen_works_the_devices_of_its_cab() {
        let event = of_screen("lightsset", [3, 32]).expect("the lights of the Vectron's screen");
        assert_eq!(event.action, rsz_input::Action::Command(Command::LightsSet));
        assert_eq!((event.value, event.phase), ([3.0, 32.0], Phase::Press));
        for name in [
            "etcsdmi",
            "generictoggle12",
            "pantographraisefront",
            "radiochannelset",
            "speedcontrolbutton4",
        ] {
            assert!(of_screen(name, [0, 0]).is_ok(), "{name}");
        }
    }

    #[test]
    fn a_screen_does_nothing_to_the_session_or_to_others() {
        for name in [
            "quitsimulation",
            "destroytrainset",
            "spawntrainset",
            "consistteleport",
            "queueevent",
            "setdatetime",
            "globalradiostop",
            "radiostopsend",
            "vehicleboost",
            "vehiclemoveforwards",
            "snapshotsave",
            "entervehicle",
            "viewturn",
            "cabchangeforward",
            "nearestcarcouplingdisconnect",
        ] {
            assert_eq!(of_screen(name, [0, 0]), Err("a screen may not give it"), "{name}");
        }
        assert_eq!(
            of_screen("no such thing", [0, 0]),
            Err("there is no such command")
        );
    }

    #[test]
    fn nothing_on_the_list_leaves_the_vehicle() {
        for command in Command::ALL
            .iter()
            .copied()
            .filter(|command| is_permitted(*command))
        {
            assert_eq!(command.info().target, Target::Vehicle, "{}", command.name());
        }
    }
}
