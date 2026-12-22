// SPDX-License-Identifier: MPL-2.0
//! The two macros the crate is written with: sets of bits, and the closed set of the valves of a kind.

/// A set of bits as a type of its own.
macro_rules! flags {
    ($(#[$meta:meta])* $name:ident($repr:ty) { $($(#[$bit_meta:meta])* $bit:ident = $value:expr;)+ }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
        #[serde(transparent)]
        pub struct $name($repr);

        impl $name {
            $($(#[$bit_meta])* pub const $bit: Self = Self($value);)+
            /// No bit set.
            pub const NONE: Self = Self(0);
            const KNOWN: $repr = 0 $(| $value)+;

            /// The bits as a number.
            pub const fn bits(self) -> $repr {
                self.0
            }

            /// The set of these bits, or nothing when one of them means nothing.
            pub const fn from_bits(bits: $repr) -> Option<Self> {
                if bits | Self::KNOWN == Self::KNOWN { Some(Self(bits)) } else { None }
            }

            /// Whether no bit is set.
            pub const fn is_empty(self) -> bool {
                self.0 == 0
            }

            /// Whether all the bits of the other set are in this one.
            pub const fn contains(self, other: Self) -> bool {
                self.0 & other.0 == other.0
            }

            /// Whether any bit of the other set is in this one.
            pub const fn intersects(self, other: Self) -> bool {
                self.0 & other.0 != 0
            }

            /// Sets the bits of the other set.
            pub fn insert(&mut self, other: Self) {
                self.0 |= other.0;
            }

            /// Clears the bits of the other set.
            pub fn remove(&mut self, other: Self) {
                self.0 &= !other.0;
            }

            /// Sets or clears the bits of the other set.
            pub fn set(&mut self, other: Self, on: bool) {
                if on { self.insert(other) } else { self.remove(other) }
            }
        }

        impl std::ops::BitOr for $name {
            type Output = Self;
            fn bitor(self, other: Self) -> Self {
                Self(self.0 | other.0)
            }
        }

        impl std::ops::BitAnd for $name {
            type Output = Self;
            fn bitand(self, other: Self) -> Self {
                Self(self.0 & other.0)
            }
        }
    };
}

/// An enum with a variant for every valve, which works as the trait object of the one it holds: the trait's methods are
/// called on the enum itself. A new valve is one line in the list.
macro_rules! valves {
    ($(#[$meta:meta])* $name:ident as $trait:ident { $($(#[$variant_meta:meta])* $variant:ident($valve:ty),)+ }) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
        #[allow(clippy::large_enum_variant)] // one for each vehicle, kept in place
        pub enum $name {
            $($(#[$variant_meta])* $variant($valve),)+
        }

        impl std::ops::Deref for $name {
            type Target = dyn $trait;
            fn deref(&self) -> &Self::Target {
                match self {
                    $(Self::$variant(valve) => valve,)+
                }
            }
        }

        impl std::ops::DerefMut for $name {
            fn deref_mut(&mut self) -> &mut Self::Target {
                match self {
                    $(Self::$variant(valve) => valve,)+
                }
            }
        }

        $(impl From<$valve> for $name {
            fn from(valve: $valve) -> Self {
                Self::$variant(valve)
            }
        })+
    };
}
