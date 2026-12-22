// SPDX-License-Identifier: MPL-2.0
//! The macro the sets of bits of this crate are written with.

/// A set of bits as a type of its own.
macro_rules! bits {
    ($( $(#[$meta:meta])* pub struct $name:ident($repr:ty) {
        $( $(#[$bit_meta:meta])* $bit:ident = $value:expr, )*
    } )*) => { $(
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
        pub struct $name(pub $repr);

        impl $name {
            /// No bit set.
            pub const NONE: Self = Self(0);
            $( $(#[$bit_meta])* pub const $bit: Self = Self($value); )*

            /// Whether no bit is set.
            pub const fn is_none(self) -> bool {
                self.0 == 0
            }

            /// Whether all the bits of the other set are in this one (`HasAll`).
            pub const fn has(self, other: Self) -> bool {
                self.0 & other.0 == other.0
            }

            /// Whether any bit of the other set is in this one (`HasAny`).
            pub const fn any(self, other: Self) -> bool {
                self.0 & other.0 != 0
            }

            /// Both sets together.
            pub const fn with(self, other: Self) -> Self {
                Self(self.0 | other.0)
            }

            /// This set without the bits of the other one.
            pub const fn without(self, other: Self) -> Self {
                Self(self.0 & !other.0)
            }

            /// Sets the bits of the other set. Whether that changed anything (`Set`).
            pub fn insert(&mut self, other: Self) -> bool {
                let before = self.0;
                self.0 |= other.0;
                self.0 != before
            }

            /// Clears the bits of the other set. Whether that changed anything (`Clear`).
            pub fn remove(&mut self, other: Self) -> bool {
                let before = self.0;
                self.0 &= !other.0;
                self.0 != before
            }
        }
    )* };
}

pub(crate) use bits;
