// SPDX-License-Identifier: MPL-2.0
//! What the devices have to know about the cab the player sits in.

use crate::command::Command;
use crate::drag::DragDirection;

/// A control of a cab which the mouse can drag: one of the 30 universal ones, or one of a wiper.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UniversalControl {
    /// How the mouse drags it. [`DragDirection::None`] for those which are only clicked.
    pub drag: DragDirection,
    /// Where it is, 0 to 1.
    pub position: f64,
}

/// The state of the controls, so that a slider starts where the control is and a lever knows how many positions there are.
/// The simulation fills it in for every call; the default is a cab without anything.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CabState {
    /// The position of the master controller and the number of the last one.
    pub master_position: u32,
    /// The number of its last position.
    pub master_positions: u32,
    /// The same for the second controller, or for shunting the field.
    pub second_position: u32,
    /// The number of its last position.
    pub second_positions: u32,
    /// Whether one wheel moves both controllers, the second one after the last position of the first (`CoupledCtrl`).
    pub coupled_controllers: bool,
    /// The train brake handle as a fraction of its travel, 0 to 1.
    pub train_brake: f64,
    /// The independent brake handle, 0 to 1.
    pub independent_brake: f64,
    /// Whether the independent brake has a Knorr valve, with a notch in the lap position.
    pub independent_brake_is_knorr: bool,
    /// The dynamic brake controller, 0 to 1.
    pub dynamic_brake: f64,
    /// The universal controls by number, starting with 0. Those missing can't be dragged.
    pub universals: Vec<UniversalControl>,
    /// The handles on the drives of the wipers, each where its wiper is.
    pub wiper_handles: [UniversalControl; 4],
    /// The knobs of the reducers of the wipers.
    pub wiper_reducers: [UniversalControl; 4],
}

impl CabState {
    /// The handle or the knob of a wiper a click with this command is for, and the command which sets it.
    pub fn of_wiper(&self, command: Command) -> Option<(UniversalControl, Command)> {
        use Command as C;
        let families = [
            (C::Wiper1Handle, C::Wiper1HandleSet, &self.wiper_handles),
            (
                C::Wiper1ReducerIncrease,
                C::Wiper1ReducerSet,
                &self.wiper_reducers,
            ),
        ];
        families.into_iter().find_map(|(first, set, controls)| {
            let wiper = command.id().checked_sub(first.id())?;
            let control = controls.get(usize::from(wiper))?;
            Some((*control, Command::from_id(set.id() + wiper)?))
        })
    }

    /// Position and number of positions of what the main controller moves.
    pub(crate) fn power(&self) -> (f64, f64) {
        if self.coupled_controllers {
            (
                f64::from(self.master_position) + f64::from(self.second_position),
                f64::from(self.master_positions) + f64::from(self.second_positions),
            )
        } else {
            (f64::from(self.master_position), f64::from(self.master_positions))
        }
    }
}
