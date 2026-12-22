// SPDX-License-Identifier: MPL-2.0
//! The macro the structs of the state are written with.

/// Structs which can be cloned, compared and written into a snapshot, with the values a new vehicle has beside the fields.
/// A field without a value starts with the default of its type.
macro_rules! state {
    ($( $(#[$meta:meta])* pub struct $name:ident {
        $( $(#[$field_meta:meta])* pub $field:ident: $type:ty $(= $value:expr)?, )*
    } )*) => { $(
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
        pub struct $name {
            $( $(#[$field_meta])* pub $field: $type, )*
        }

        impl Default for $name {
            fn default() -> Self {
                Self { $( $field: $crate::types::state_macro::state!(@value $($value)?), )* }
            }
        }
    )* };
    (@value) => { Default::default() };
    (@value $value:expr) => { $value };
}

pub(crate) use state;

state! {
    /// A device with a switch: a pump, a fan, a heater (`basic_device`). How it is started is in the definition.
    pub struct Device {
        /// Allowed or asked to work (`is_enabled`).
        pub enabled: bool,
        /// Asked to stop (`is_disabled`).
        pub disabled: bool,
        /// Works (`is_active`).
        pub active: bool,
    }
}
