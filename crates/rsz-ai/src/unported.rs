// SPDX-License-Identifier: MPL-2.0
//! The parts of the original which aren't written yet, so that none is missing in silence.
//!
//! The modules of the second half declare them with the `unported!` macro. Such a function does nothing but note its name:
//! [`crate::Drivers::take_unported`] gives the names met since, [`crate::unported`] all of them. Whoever writes a part takes its
//! function out of the macro, with the same signature, and the name disappears from both lists by itself.

/// Declares methods of [`crate::Driver`] which aren't written yet, and the list of their names, `UNPORTED`. Each gives back a
/// value which changes nothing.
macro_rules! unported {
    ($( $(#[$meta:meta])* $name:literal fn $function:ident( $($arg:ident: $type:ty),* $(,)? ) -> $result:ty = $neutral:expr; )*) => {
        /// The functions of this module which only note that they aren't written yet, by the C++ they come from.
        pub(crate) const UNPORTED: &[&str] = &[ $($name,)* ];

        impl $crate::driver::Driver {
            $(
                $(#[$meta])*
                #[allow(unused_variables, clippy::unused_unit, dead_code)]
                pub(crate) fn $function(&mut self, scene: &mut $crate::scene::Scene<'_, '_>, $($arg: $type),*) -> $result {
                    scene.unported($name);
                    $neutral
                }
            )*
        }
    };
}

pub(crate) use unported;
