// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/blackbox.cpp (writer::payload), docs/blackbox_doc.md
//! The numbers and texts of a record as bytes. A structure made by `wire!` is written and read by the one list of its
//! fields, so the two can't differ.

use std::num::NonZeroU32;

use rsz_core::glam::{DVec3, Vec3};
use serde::{Deserialize, Serialize};

/// The number of a vehicle in a recording, from 1 up.
pub type VehicleNo = NonZeroU32;

/// The number of a signal in a recording, from 0 up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SignalNo(pub u32);

/// What stands for a signal which isn't on the map.
const NO_SIGNAL: u32 = 0xffff_ffff;

/// The bytes of a record which are left to read.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Bytes<'b>(pub &'b [u8]);

impl Bytes<'_> {
    pub fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*head)
    }

    pub fn left(&self) -> usize {
        self.0.len()
    }
}

/// Something a record is made of.
pub(crate) trait Wire: Sized {
    /// The fewest bytes it takes: no more of them can be in a list than there is room for.
    const LEAST: usize;
    fn put(&self, out: &mut Vec<u8>);
    fn take(bytes: &mut Bytes<'_>) -> Option<Self>;
}

macro_rules! numbers {
    ($($kind:ty),*) => {$(
        impl Wire for $kind {
            const LEAST: usize = size_of::<$kind>();
            fn put(&self, out: &mut Vec<u8>) {
                out.extend_from_slice(&self.to_le_bytes());
            }
            fn take(bytes: &mut Bytes<'_>) -> Option<Self> {
                bytes.array().map(<$kind>::from_le_bytes)
            }
        }
    )*};
}
numbers!(u8, i8, u16, i16, u32, f32, f64);

impl Wire for bool {
    const LEAST: usize = 1;
    fn put(&self, out: &mut Vec<u8>) {
        out.push(u8::from(*self));
    }
    fn take(bytes: &mut Bytes<'_>) -> Option<Self> {
        u8::take(bytes).map(|byte| byte != 0)
    }
}

/// -1 stands for none.
impl Wire for Option<f32> {
    const LEAST: usize = 4;
    fn put(&self, out: &mut Vec<u8>) {
        self.unwrap_or(-1.0).put(out);
    }
    fn take(bytes: &mut Bytes<'_>) -> Option<Self> {
        f32::take(bytes).map(|value| Some(value).filter(|value| *value >= 0.0))
    }
}

/// -1 stands for none.
impl Wire for Option<i16> {
    const LEAST: usize = 2;
    fn put(&self, out: &mut Vec<u8>) {
        self.unwrap_or(-1).put(out);
    }
    fn take(bytes: &mut Bytes<'_>) -> Option<Self> {
        i16::take(bytes).map(|value| Some(value).filter(|value| *value != -1))
    }
}

impl Wire for VehicleNo {
    const LEAST: usize = 4;
    fn put(&self, out: &mut Vec<u8>) {
        self.get().put(out);
    }
    fn take(bytes: &mut Bytes<'_>) -> Option<Self> {
        u32::take(bytes).and_then(VehicleNo::new)
    }
}

/// 0 stands for none.
impl Wire for Option<VehicleNo> {
    const LEAST: usize = 4;
    fn put(&self, out: &mut Vec<u8>) {
        self.map_or(0, VehicleNo::get).put(out);
    }
    fn take(bytes: &mut Bytes<'_>) -> Option<Self> {
        u32::take(bytes).map(VehicleNo::new)
    }
}

impl Wire for SignalNo {
    const LEAST: usize = 4;
    fn put(&self, out: &mut Vec<u8>) {
        self.0.put(out);
    }
    fn take(bytes: &mut Bytes<'_>) -> Option<Self> {
        u32::take(bytes).map(SignalNo)
    }
}

/// `0xFFFFFFFF` stands for none.
impl Wire for Option<SignalNo> {
    const LEAST: usize = 4;
    fn put(&self, out: &mut Vec<u8>) {
        self.map_or(NO_SIGNAL, |signal| signal.0).put(out);
    }
    fn take(bytes: &mut Bytes<'_>) -> Option<Self> {
        u32::take(bytes).map(|number| Some(SignalNo(number)).filter(|_| number != NO_SIGNAL))
    }
}

impl Wire for Vec3 {
    const LEAST: usize = 12;
    fn put(&self, out: &mut Vec<u8>) {
        self.to_array().iter().for_each(|value| value.put(out));
    }
    fn take(bytes: &mut Bytes<'_>) -> Option<Self> {
        Some(Vec3::new(f32::take(bytes)?, f32::take(bytes)?, f32::take(bytes)?))
    }
}

impl Wire for DVec3 {
    const LEAST: usize = 24;
    fn put(&self, out: &mut Vec<u8>) {
        self.to_array().iter().for_each(|value| value.put(out));
    }
    fn take(bytes: &mut Bytes<'_>) -> Option<Self> {
        Some(DVec3::new(
            f64::take(bytes)?,
            f64::take(bytes)?,
            f64::take(bytes)?,
        ))
    }
}

/// UTF-8 after its length in groups of 7 bits, the low one first, as `BinaryWriter` of .NET writes a text.
impl Wire for String {
    const LEAST: usize = 1;
    fn put(&self, out: &mut Vec<u8>) {
        let mut length = u32::try_from(self.len()).unwrap_or(u32::MAX);
        while length >= 0x80 {
            out.push(length as u8 | 0x80);
            length >>= 7;
        }
        out.push(length as u8);
        out.extend_from_slice(self.as_bytes());
    }
    fn take(bytes: &mut Bytes<'_>) -> Option<Self> {
        let mut length = 0_u64;
        for group in 0..5 {
            let byte = u8::take(bytes)?;
            length |= u64::from(byte & 0x7f) << (7 * group);
            if byte < 0x80 {
                let (text, rest) = bytes.0.split_at_checked(usize::try_from(length).ok()?)?;
                bytes.0 = rest;
                return Some(String::from_utf8_lossy(text).into_owned());
            }
        }
        None
    }
}

/// A list after the count of what is in it.
impl<T: Wire> Wire for Vec<T> {
    const LEAST: usize = 4;
    fn put(&self, out: &mut Vec<u8>) {
        u32::try_from(self.len()).unwrap_or(u32::MAX).put(out);
        self.iter().for_each(|one| one.put(out));
    }
    fn take(bytes: &mut Bytes<'_>) -> Option<Self> {
        let count = usize::try_from(u32::take(bytes)?).ok()?;
        if count > bytes.left() / T::LEAST {
            return None;
        }
        (0..count).map(|_| T::take(bytes)).collect()
    }
}

/// A structure whose bytes are those of its fields in their order.
macro_rules! wire {
    ($($(#[$about:meta])* $name:ident { $($(#[$doc:meta])* $field:ident: $kind:ty,)* })*) => {$(
        $(#[$about])*
        #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
        pub struct $name {
            $($(#[$doc])* pub $field: $kind,)*
        }
        impl $crate::blackbox::wire::Wire for $name {
            const LEAST: usize = 0 $(+ <$kind as $crate::blackbox::wire::Wire>::LEAST)*;
            fn put(&self, out: &mut Vec<u8>) {
                $(<$kind as $crate::blackbox::wire::Wire>::put(&self.$field, out);)*
            }
            fn take(bytes: &mut $crate::blackbox::wire::Bytes<'_>) -> Option<Self> {
                Some(Self { $($field: <$kind as $crate::blackbox::wire::Wire>::take(bytes)?,)* })
            }
        }
    )*};
}
pub(crate) use wire;

/// A set of bits, each with a name.
macro_rules! bits {
    ($($(#[$about:meta])* $name:ident($repr:ty) { $($(#[$doc:meta])* $flag:ident = $value:expr;)* })*) => {$(
        $(#[$about])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
        pub struct $name(pub $repr);
        impl $name {
            $($(#[$doc])* pub const $flag: Self = Self($value);)*
            /// Whether all of these are set.
            pub fn has(self, flags: Self) -> bool {
                self.0 & flags.0 == flags.0
            }
            /// These too, if the condition holds.
            #[must_use]
            pub fn with(self, flags: Self, condition: bool) -> Self {
                if condition { self | flags } else { self }
            }
        }
        impl std::ops::BitOr for $name {
            type Output = Self;
            fn bitor(self, other: Self) -> Self {
                Self(self.0 | other.0)
            }
        }
        impl $crate::blackbox::wire::Wire for $name {
            const LEAST: usize = size_of::<$repr>();
            fn put(&self, out: &mut Vec<u8>) {
                self.0.put(out);
            }
            fn take(bytes: &mut $crate::blackbox::wire::Bytes<'_>) -> Option<Self> {
                <$repr>::take(bytes).map(Self)
            }
        }
    )*};
}
pub(crate) use bits;

/// One of a few things, by its code. A code of a later version is kept as it is.
macro_rules! codes {
    ($($(#[$about:meta])* $name:ident { $($(#[$doc:meta])* $variant:ident = $code:literal,)* })*) => {$(
        $(#[$about])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
        pub enum $name {
            $($(#[$doc])* $variant,)*
            /// A code this version doesn't know.
            Other(u8),
        }
        impl $name {
            /// The code in the file.
            pub fn code(self) -> u8 {
                match self {
                    $(Self::$variant => $code,)*
                    Self::Other(code) => code,
                }
            }
            /// What the code stands for.
            pub fn from_code(code: u8) -> Self {
                match code {
                    $($code => Self::$variant,)*
                    code => Self::Other(code),
                }
            }
        }
        impl $crate::blackbox::wire::Wire for $name {
            const LEAST: usize = 1;
            fn put(&self, out: &mut Vec<u8>) {
                out.push(self.code());
            }
            fn take(bytes: &mut $crate::blackbox::wire::Bytes<'_>) -> Option<Self> {
                u8::take(bytes).map(Self::from_code)
            }
        }
    )*};
}
pub(crate) use codes;
