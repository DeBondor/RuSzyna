// SPDX-License-Identifier: MPL-2.0
//! What came from another machine is looked through before it gets to the vehicles: any value which can be written down.

use std::fmt::Display;

use rsz_physics::VehicleCommand;
use serde::ser::{
    self, Serialize, SerializeMap, SerializeSeq, SerializeStruct, SerializeStructVariant, SerializeTuple,
    SerializeTupleStruct, SerializeTupleVariant,
};
use thiserror::Error;

/// Nothing of the vehicles is nested deeper.
const DEEPEST: u32 = 64;

/// How much a value may hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The longest text, in bytes.
    pub text: usize,
    /// The longest list.
    pub items: usize,
    /// Its numbers are all finite. Else only those are refused which are no numbers.
    pub finite: bool,
}

impl Limits {
    /// Of a command: nothing it names is long.
    pub const COMMAND: Self = Self {
        text: 256,
        items: 256,
        finite: true,
    };
    /// Of the state of a train.
    pub const STATE: Self = Self {
        text: 1024,
        items: 4096,
        finite: false,
    };
}

/// What is wrong with a value.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum Unsound {
    /// A text is too long.
    #[error("a text of {0} bytes")]
    LongText(usize),
    /// A list is too long.
    #[error("a list of more than {0} items")]
    LongList(usize),
    /// A number is none, or not finite.
    #[error("a number which isn't finite")]
    Number,
    /// It is nested too deep.
    #[error("nested too deep")]
    TooDeep,
    /// It can't be written down.
    #[error("{0}")]
    Other(String),
}

impl ser::Error for Unsound {
    fn custom<T: Display>(message: T) -> Self {
        Self::Other(message.to_string())
    }
}

/// Looks through a value: its texts, its lists and its numbers.
pub fn check<T: Serialize + ?Sized>(value: &T, limits: &Limits) -> Result<(), Unsound> {
    value.serialize(Inspector { limits, depth: 0 })
}

/// Looks through a command from another machine. The physics itself refuses numbers which make no sense for the command.
pub fn check_command(command: &VehicleCommand) -> Result<(), Unsound> {
    check(command, &Limits::COMMAND)
}

/// Goes through a value as if to write it, and writes nothing.
#[derive(Clone, Copy)]
struct Inspector<'l> {
    limits: &'l Limits,
    depth: u32,
}

impl Inspector<'_> {
    fn number(self, value: f64) -> Result<(), Unsound> {
        let sound = if self.limits.finite {
            value.is_finite()
        } else {
            !value.is_nan()
        };
        if sound { Ok(()) } else { Err(Unsound::Number) }
    }

    fn inside(self) -> Result<Self, Unsound> {
        if self.depth >= DEEPEST {
            return Err(Unsound::TooDeep);
        }
        Ok(Self {
            depth: self.depth + 1,
            ..self
        })
    }

    fn list(self) -> Result<List<Self>, Unsound> {
        Ok(List {
            inside: self.inside()?,
            items: 0,
        })
    }
}

/// A list being gone through.
struct List<I> {
    inside: I,
    items: usize,
}

impl List<Inspector<'_>> {
    fn item<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Unsound> {
        self.items += 1;
        if self.items > self.inside.limits.items {
            return Err(Unsound::LongList(self.inside.limits.items));
        }
        value.serialize(self.inside)
    }
}

/// The kinds of values with nothing to look at.
macro_rules! sound {
    ($($name:ident: $type:ty),*) => { $(
        fn $name(self, _value: $type) -> Result<(), Unsound> {
            Ok(())
        }
    )* };
}

impl<'l> ser::Serializer for Inspector<'l> {
    type Ok = ();
    type Error = Unsound;
    type SerializeSeq = List<Self>;
    type SerializeTuple = List<Self>;
    type SerializeTupleStruct = List<Self>;
    type SerializeTupleVariant = List<Self>;
    type SerializeMap = List<Self>;
    type SerializeStruct = List<Self>;
    type SerializeStructVariant = List<Self>;

    sound!(
        serialize_bool: bool, serialize_i8: i8, serialize_i16: i16, serialize_i32: i32, serialize_i64: i64,
        serialize_i128: i128, serialize_u8: u8, serialize_u16: u16, serialize_u32: u32, serialize_u64: u64,
        serialize_u128: u128, serialize_char: char, serialize_unit_struct: &'static str
    );

    fn serialize_f32(self, value: f32) -> Result<(), Unsound> {
        self.number(f64::from(value))
    }

    fn serialize_f64(self, value: f64) -> Result<(), Unsound> {
        self.number(value)
    }

    fn serialize_str(self, value: &str) -> Result<(), Unsound> {
        if value.len() > self.limits.text {
            Err(Unsound::LongText(value.len()))
        } else {
            Ok(())
        }
    }

    fn serialize_bytes(self, value: &[u8]) -> Result<(), Unsound> {
        if value.len() > self.limits.items {
            Err(Unsound::LongList(self.limits.items))
        } else {
            Ok(())
        }
    }

    fn serialize_none(self) -> Result<(), Unsound> {
        Ok(())
    }

    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> Result<(), Unsound> {
        value.serialize(self.inside()?)
    }

    fn serialize_unit(self) -> Result<(), Unsound> {
        Ok(())
    }

    fn serialize_unit_variant(self, _: &'static str, _: u32, _: &'static str) -> Result<(), Unsound> {
        Ok(())
    }

    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        value: &T,
    ) -> Result<(), Unsound> {
        value.serialize(self.inside()?)
    }

    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        value: &T,
    ) -> Result<(), Unsound> {
        value.serialize(self.inside()?)
    }

    fn serialize_seq(self, _: Option<usize>) -> Result<List<Self>, Unsound> {
        self.list()
    }

    fn serialize_tuple(self, _: usize) -> Result<List<Self>, Unsound> {
        self.list()
    }

    fn serialize_tuple_struct(self, _: &'static str, _: usize) -> Result<List<Self>, Unsound> {
        self.list()
    }

    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<List<Self>, Unsound> {
        self.list()
    }

    fn serialize_map(self, _: Option<usize>) -> Result<List<Self>, Unsound> {
        self.list()
    }

    fn serialize_struct(self, _: &'static str, _: usize) -> Result<List<Self>, Unsound> {
        self.list()
    }

    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<List<Self>, Unsound> {
        self.list()
    }
}

/// Lists whose items come one by one, without names.
macro_rules! list {
    ($($trait:ident::$item:ident),*) => { $(
        impl $trait for List<Inspector<'_>> {
            type Ok = ();
            type Error = Unsound;

            fn $item<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Unsound> {
                self.item(value)
            }

            fn end(self) -> Result<(), Unsound> {
                Ok(())
            }
        }
    )* };
}

list!(
    SerializeSeq::serialize_element,
    SerializeTuple::serialize_element,
    SerializeTupleStruct::serialize_field,
    SerializeTupleVariant::serialize_field
);

impl SerializeMap for List<Inspector<'_>> {
    type Ok = ();
    type Error = Unsound;

    fn serialize_key<T: Serialize + ?Sized>(&mut self, key: &T) -> Result<(), Unsound> {
        self.item(key)
    }

    fn serialize_value<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Unsound> {
        value.serialize(self.inside)
    }

    fn end(self) -> Result<(), Unsound> {
        Ok(())
    }
}

/// Structures, whose fields have names.
macro_rules! structure {
    ($($trait:ident),*) => { $(
        impl $trait for List<Inspector<'_>> {
            type Ok = ();
            type Error = Unsound;

            fn serialize_field<T: Serialize + ?Sized>(&mut self, _: &'static str, value: &T) -> Result<(), Unsound> {
                self.item(value)
            }

            fn end(self) -> Result<(), Unsound> {
                Ok(())
            }
        }
    )* };
}

structure!(SerializeStruct, SerializeStructVariant);

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_core::End;

    fn why(why: impl Into<String>) -> VehicleCommand {
        VehicleCommand::CrushEnd {
            end: End::Front,
            depth: 0.1,
            why: why.into(),
        }
    }

    #[test]
    fn a_command_with_a_long_text_or_no_number_is_refused() {
        assert_eq!(check_command(&why("a crash")), Ok(()));
        assert_eq!(check_command(&why("x".repeat(257))), Err(Unsound::LongText(257)));
        let odd = VehicleCommand::CrushEnd {
            end: End::Front,
            depth: f64::NAN,
            why: String::new(),
        };
        assert_eq!(check_command(&odd), Err(Unsound::Number));
        let far = VehicleCommand::SetVelocity {
            velocity: f64::INFINITY,
        };
        assert_eq!(check_command(&far), Err(Unsound::Number));
        assert_eq!(check(&far, &Limits::STATE), Ok(()));
    }

    #[test]
    fn lists_have_an_end() {
        let limits = Limits {
            text: 3,
            items: 2,
            finite: false,
        };
        assert_eq!(check(&vec![1, 2], &limits), Ok(()));
        assert_eq!(check(&vec![1, 2, 3], &limits), Err(Unsound::LongList(2)));
        assert_eq!(check(&Some(("abcd", 1)), &limits), Err(Unsound::LongText(4)));
        let map = std::collections::BTreeMap::from([(1, f32::NAN)]);
        assert_eq!(check(&map, &limits), Err(Unsound::Number));
    }

    #[test]
    fn a_deep_value_is_refused() {
        #[derive(serde::Serialize)]
        struct Deep(Option<Box<Deep>>);
        let mut deep = Deep(None);
        for _ in 0..100 {
            deep = Deep(Some(Box::new(deep)));
        }
        assert_eq!(check(&deep, &Limits::STATE), Err(Unsound::TooDeep));
    }
}
