// SPDX-License-Identifier: MPL-2.0
//! The parts of the original which aren't written yet, so that none is missing in silence.
//!
//! The modules of the colleagues declare what the step and the commands call with the `unported!` macro. Such a function
//! does nothing but note its name: [`crate::Fleet::take_unported`] gives the names met while stepping, [`list`] all of
//! them. Whoever writes a part moves its function out of the macro, with the same signature, and the name disappears from
//! both lists by itself.
//!
//! ```text
//! unported! {
//!     steps {
//!         /// The voltage of the battery after the step. `electrics.cpp: UpdateBatteryVoltage`
//!         "electrics.cpp: UpdateBatteryVoltage" fn update_battery_voltage(dt: f64) -> () = ();
//!     }
//!     commands {
//!         /// Switches the battery. `electrics.cpp: BatterySwitch`
//!         "electrics.cpp: BatterySwitch" fn battery_switch(on: bool, scope: Scope);
//!     }
//! }
//! ```

/// Declares functions which aren't written yet, and the list of their names, `UNPORTED`.
///
/// `steps` give back a value which changes nothing. `commands` give back [`crate::CommandError::Unported`].
macro_rules! unported {
    (
        steps { $( $(#[$step_meta:meta])* $step_name:literal fn $step:ident( $($step_arg:ident: $step_type:ty),* $(,)? ) -> $step_result:ty = $neutral:expr; )* }
        commands { $( $(#[$command_meta:meta])* $command_name:literal fn $command:ident( $($command_arg:ident: $command_type:ty),* $(,)? ); )* }
    ) => {
        /// The functions of this module which only note that they aren't written yet, by the C++ they come from.
        pub const UNPORTED: &[&str] = &[ $($step_name,)* $($command_name,)* ];

        $(
            $(#[$step_meta])*
            #[allow(clippy::too_many_arguments, unused_variables, clippy::unused_unit)]
            pub fn $step(turn: &mut $crate::fleet::Turn<'_, '_>, $($step_arg: $step_type),*) -> $step_result {
                turn.unported($step_name);
                $neutral
            }
        )*
        $(
            $(#[$command_meta])*
            #[allow(clippy::too_many_arguments, unused_variables)]
            pub fn $command(turn: &mut $crate::fleet::Turn<'_, '_>, $($command_arg: $command_type),*) -> $crate::commands::CommandResult {
                turn.unported($command_name);
                Err($crate::commands::CommandError::Unported($command_name.into()))
            }
        )*
    };
}

pub(crate) use unported;

/// Every part of the original this crate knows of and doesn't do yet, by the C++ file and function.
pub fn list() -> Vec<&'static str> {
    [
        crate::traction::UNPORTED,
        crate::controllers::UNPORTED,
        crate::electrics::UNPORTED,
        crate::diesel::UNPORTED,
        crate::air::UNPORTED,
        crate::doors::UNPORTED,
        crate::cab::UNPORTED,
        crate::commands::UNPORTED,
        crate::collisions::UNPORTED,
        crate::security::UNPORTED,
        crate::load::UNPORTED,
        crate::road::UNPORTED,
        crate::offtrack::UNPORTED,
    ]
    .concat()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    #[test]
    fn every_unported_part_names_its_source_once() {
        let parts = super::list();
        let names: BTreeSet<_> = parts.iter().collect();
        assert_eq!(names.len(), parts.len(), "a part is listed twice");
        for part in parts {
            assert!(
                part.contains(".cpp: ") || part.contains(".h: "),
                "{part} doesn't name its C++ file"
            );
        }
    }
}
