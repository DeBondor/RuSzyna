// SPDX-License-Identifier: MPL-2.0
//! Goes through a part of a saved state for the numbers of the things of the scenery in it: to find out which there are, or to give
//! them others.
//!
//! Every such number has a type of its own, which serde tells the name of. So no part of the state has to be known here, and one which is
//! added later is gone through as well. What is written is the format of `postcard`, and the part is read back from it.

use serde::de::DeserializeOwned;
use serde::ser::{self, Serialize, Serializer};
use serde::{Deserialize, Serialize as SerializeDerive};

/// What a number of a scenery is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, SerializeDerive, Deserialize)]
pub(crate) enum Kind {
    Track,
    Event,
    Cell,
    Model,
    Sound,
    Launcher,
    Source,
    Wire,
    Part,
}

impl Kind {
    /// By the name of the type of the number.
    fn of(name: &str) -> Option<Self> {
        Some(match name {
            "TrackId" => Self::Track,
            "EventId" => Self::Event,
            "MemCellId" => Self::Cell,
            "InstanceId" => Self::Model,
            "SoundId" => Self::Sound,
            "LauncherId" => Self::Launcher,
            // the events and the wires count the same sources
            "PowerSourceId" | "SourceId" => Self::Source,
            "WireId" => Self::Wire,
            "PartId" => Self::Part,
            _ => return None,
        })
    }
}

/// Who is asked about every number.
pub(crate) trait Numbers {
    /// The number to be written for this one. None: the thing isn't there any more. Then the entry of the nearest list it is in is left
    /// out, or what may be nothing is nothing.
    fn take(&mut self, kind: Kind, number: u32) -> Option<u32>;
}

/// A field which gets another value: the name of the structure, that of the field, and the value as `postcard` writes it.
pub(crate) type Field = (&'static str, &'static str, Vec<u8>);

/// Goes through a part and writes it with the numbers it is given.
pub(crate) fn write<T: Serialize + ?Sized>(
    part: &T,
    numbers: &mut dyn Numbers,
    fields: &[Field],
) -> Result<Vec<u8>, postcard::Error> {
    let mut writer = Writer {
        out: Vec::new(),
        numbers,
        fields,
        lost: false,
    };
    part.serialize(&mut writer)?;
    Ok(writer.out)
}

/// The same part with other numbers.
pub(crate) fn rewrite<T: Serialize + DeserializeOwned>(
    part: &T,
    numbers: &mut dyn Numbers,
    fields: &[Field],
) -> Result<T, postcard::Error> {
    postcard::from_bytes(&write(part, numbers, fields)?)
}

struct Writer<'a> {
    out: Vec<u8>,
    numbers: &'a mut dyn Numbers,
    fields: &'a [Field],
    /// Something was written which isn't there any more.
    lost: bool,
}

/// Seven bits a byte, the lowest first.
fn varint(mut value: u128) -> Vec<u8> {
    let mut bytes = Vec::new();
    while value >= 0x80 {
        bytes.push(value as u8 | 0x80);
        value >>= 7;
    }
    bytes.push(value as u8);
    bytes
}

/// A signed number with its sign in the lowest bit.
fn zigzag(value: i128) -> u128 {
    ((value << 1) ^ (value >> 127)) as u128
}

impl Writer<'_> {
    fn number(&mut self, value: u128) -> Result<(), postcard::Error> {
        self.out.extend(varint(value));
        Ok(())
    }

    /// Writes an entry of a list or what may be nothing. False: something in it is lost, and nothing was written.
    fn entry(
        &mut self,
        write: impl FnOnce(&mut Self) -> Result<(), postcard::Error>,
    ) -> Result<bool, postcard::Error> {
        let start = self.out.len();
        // what was lost beside this entry is none of its business
        let before = std::mem::take(&mut self.lost);
        write(self)?;
        let lost = std::mem::replace(&mut self.lost, before);
        if lost {
            self.out.truncate(start);
        }
        Ok(!lost)
    }
}

/// What has several parts.
struct Parts<'w, 'a> {
    writer: &'w mut Writer<'a>,
    name: &'static str,
    /// Where the number of entries stands, and what stands there, for a list or a map.
    counted: Option<(usize, usize)>,
    count: usize,
    /// Of a map: where the entry begins whose key is written, and what was lost before it.
    key: Option<(usize, bool)>,
}

impl<'w, 'a> Parts<'w, 'a> {
    fn fixed(writer: &'w mut Writer<'a>, name: &'static str) -> Self {
        Self {
            writer,
            name,
            counted: None,
            count: 0,
            key: None,
        }
    }

    fn list(writer: &'w mut Writer<'a>, length: Option<usize>) -> Result<Self, postcard::Error> {
        let length = length.ok_or(postcard::Error::SerializeSeqLengthUnknown)?;
        let counted = Some((writer.out.len(), length));
        writer.number(length as u128)?;
        Ok(Self {
            counted,
            ..Self::fixed(writer, "")
        })
    }

    /// Writes how many entries there are after all.
    fn finish(self) -> Result<(), postcard::Error> {
        if let Some((place, length)) = self.counted.filter(|(_, length)| *length != self.count) {
            let end = place + varint(length as u128).len();
            self.writer.out.splice(place..end, varint(self.count as u128));
        }
        Ok(())
    }
}

macro_rules! whole_numbers {
    ($($name:ident: $kind:ty => |$value:ident| $number:expr),* $(,)?) => {$(
        fn $name(self, $value: $kind) -> Result<(), postcard::Error> {
            self.number($number)
        }
    )*};
}

impl<'w, 'a> Serializer for &'w mut Writer<'a> {
    type Ok = ();
    type Error = postcard::Error;
    type SerializeSeq = Parts<'w, 'a>;
    type SerializeTuple = Parts<'w, 'a>;
    type SerializeTupleStruct = Parts<'w, 'a>;
    type SerializeTupleVariant = Parts<'w, 'a>;
    type SerializeMap = Parts<'w, 'a>;
    type SerializeStruct = Parts<'w, 'a>;
    type SerializeStructVariant = Parts<'w, 'a>;

    whole_numbers! {
        serialize_u16: u16 => |value| value.into(),
        serialize_u32: u32 => |value| value.into(),
        serialize_u64: u64 => |value| value.into(),
        serialize_u128: u128 => |value| value,
        serialize_i16: i16 => |value| zigzag(value.into()),
        serialize_i32: i32 => |value| zigzag(value.into()),
        serialize_i64: i64 => |value| zigzag(value.into()),
        serialize_i128: i128 => |value| zigzag(value),
    }

    fn is_human_readable(&self) -> bool {
        false
    }

    fn serialize_bool(self, value: bool) -> Result<(), postcard::Error> {
        self.serialize_u8(value.into())
    }

    fn serialize_u8(self, value: u8) -> Result<(), postcard::Error> {
        self.out.push(value);
        Ok(())
    }

    fn serialize_i8(self, value: i8) -> Result<(), postcard::Error> {
        self.serialize_u8(value.to_le_bytes()[0])
    }

    fn serialize_f32(self, value: f32) -> Result<(), postcard::Error> {
        self.out.extend(value.to_le_bytes());
        Ok(())
    }

    fn serialize_f64(self, value: f64) -> Result<(), postcard::Error> {
        self.out.extend(value.to_le_bytes());
        Ok(())
    }

    fn serialize_char(self, value: char) -> Result<(), postcard::Error> {
        self.serialize_str(value.encode_utf8(&mut [0; 4]))
    }

    fn serialize_str(self, value: &str) -> Result<(), postcard::Error> {
        self.serialize_bytes(value.as_bytes())
    }

    fn serialize_bytes(self, value: &[u8]) -> Result<(), postcard::Error> {
        self.number(value.len() as u128)?;
        self.out.extend(value);
        Ok(())
    }

    fn serialize_none(self) -> Result<(), postcard::Error> {
        self.serialize_u8(0)
    }

    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> Result<(), postcard::Error> {
        let is_there = self.entry(|writer| {
            writer.serialize_u8(1)?;
            value.serialize(writer)
        })?;
        if is_there { Ok(()) } else { self.serialize_none() }
    }

    fn serialize_unit(self) -> Result<(), postcard::Error> {
        Ok(())
    }

    fn serialize_unit_struct(self, _: &'static str) -> Result<(), postcard::Error> {
        Ok(())
    }

    fn serialize_unit_variant(
        self,
        _: &'static str,
        index: u32,
        _: &'static str,
    ) -> Result<(), postcard::Error> {
        self.serialize_u32(index)
    }

    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        self,
        name: &'static str,
        value: &T,
    ) -> Result<(), postcard::Error> {
        let start = self.out.len();
        value.serialize(&mut *self)?;
        let Some(kind) = Kind::of(name) else {
            return Ok(());
        };
        let number: u32 = postcard::from_bytes(self.out.get(start..).unwrap_or_default())?;
        self.out.truncate(start);
        match self.numbers.take(kind, number) {
            Some(number) => self.serialize_u32(number),
            None => {
                self.lost = true;
                Ok(())
            }
        }
    }

    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        index: u32,
        _: &'static str,
        value: &T,
    ) -> Result<(), postcard::Error> {
        self.serialize_u32(index)?;
        value.serialize(self)
    }

    fn serialize_seq(self, length: Option<usize>) -> Result<Parts<'w, 'a>, postcard::Error> {
        Parts::list(self, length)
    }

    fn serialize_tuple(self, _: usize) -> Result<Parts<'w, 'a>, postcard::Error> {
        Ok(Parts::fixed(self, ""))
    }

    fn serialize_tuple_struct(self, name: &'static str, _: usize) -> Result<Parts<'w, 'a>, postcard::Error> {
        Ok(Parts::fixed(self, name))
    }

    fn serialize_tuple_variant(
        self,
        _: &'static str,
        index: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Parts<'w, 'a>, postcard::Error> {
        self.serialize_u32(index)?;
        Ok(Parts::fixed(self, ""))
    }

    fn serialize_map(self, length: Option<usize>) -> Result<Parts<'w, 'a>, postcard::Error> {
        Parts::list(self, length)
    }

    fn serialize_struct(self, name: &'static str, _: usize) -> Result<Parts<'w, 'a>, postcard::Error> {
        Ok(Parts::fixed(self, name))
    }

    fn serialize_struct_variant(
        self,
        _: &'static str,
        index: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Parts<'w, 'a>, postcard::Error> {
        self.serialize_u32(index)?;
        Ok(Parts::fixed(self, ""))
    }
}

impl ser::SerializeSeq for Parts<'_, '_> {
    type Ok = ();
    type Error = postcard::Error;

    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), postcard::Error> {
        self.count += usize::from(self.writer.entry(|writer| value.serialize(writer))?);
        Ok(())
    }

    fn end(self) -> Result<(), postcard::Error> {
        self.finish()
    }
}

impl ser::SerializeMap for Parts<'_, '_> {
    type Ok = ();
    type Error = postcard::Error;

    fn serialize_key<T: Serialize + ?Sized>(&mut self, key: &T) -> Result<(), postcard::Error> {
        self.key = Some((self.writer.out.len(), std::mem::take(&mut self.writer.lost)));
        key.serialize(&mut *self.writer)
    }

    fn serialize_value<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), postcard::Error> {
        value.serialize(&mut *self.writer)?;
        let (start, before) = self.key.take().unwrap_or((self.writer.out.len(), false));
        if std::mem::replace(&mut self.writer.lost, before) {
            self.writer.out.truncate(start);
        } else {
            self.count += 1;
        }
        Ok(())
    }

    fn end(self) -> Result<(), postcard::Error> {
        self.finish()
    }
}

macro_rules! fixed_parts {
    ($($kind:ident::$part:ident),* $(,)?) => {$(
        impl ser::$kind for Parts<'_, '_> {
            type Ok = ();
            type Error = postcard::Error;

            fn $part<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), postcard::Error> {
                value.serialize(&mut *self.writer)
            }

            fn end(self) -> Result<(), postcard::Error> {
                Ok(())
            }
        }
    )*};
}

fixed_parts! {
    SerializeTuple::serialize_element,
    SerializeTupleStruct::serialize_field,
    SerializeTupleVariant::serialize_field,
}

impl ser::SerializeStruct for Parts<'_, '_> {
    type Ok = ();
    type Error = postcard::Error;

    fn serialize_field<T: Serialize + ?Sized>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), postcard::Error> {
        let mut fields = self.writer.fields.iter();
        match fields.find(|(name, field, _)| (*name, *field) == (self.name, key)) {
            Some((_, _, bytes)) => {
                self.writer.out.extend(bytes);
                Ok(())
            }
            None => value.serialize(&mut *self.writer),
        }
    }

    fn end(self) -> Result<(), postcard::Error> {
        Ok(())
    }
}

impl ser::SerializeStructVariant for Parts<'_, '_> {
    type Ok = ();
    type Error = postcard::Error;

    fn serialize_field<T: Serialize + ?Sized>(
        &mut self,
        _: &'static str,
        value: &T,
    ) -> Result<(), postcard::Error> {
        value.serialize(&mut *self.writer)
    }

    fn end(self) -> Result<(), postcard::Error> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use proptest::prelude::*;
    use rsz_core::{EventId, InstanceId, TrackId, WireId};

    use super::*;

    /// Everything stays.
    struct Same;

    impl Numbers for Same {
        fn take(&mut self, _: Kind, number: u32) -> Option<u32> {
            Some(number)
        }
    }

    /// Tracks are ten further, and what has an odd number otherwise is gone.
    struct Moved;

    impl Numbers for Moved {
        fn take(&mut self, kind: Kind, number: u32) -> Option<u32> {
            match kind {
                Kind::Track => Some(number + 10),
                _ => number.is_multiple_of(2).then_some(number),
            }
        }
    }

    #[derive(Clone, Debug, PartialEq, SerializeDerive, Deserialize)]
    enum Shape {
        Nothing,
        One(InstanceId),
        Two(i16, char),
        Named { far: f32, name: String },
    }

    #[derive(Clone, Debug, PartialEq, SerializeDerive, Deserialize)]
    struct Everything {
        small: (u8, i8, bool, u16),
        large: (i32, i64, u64, f64),
        shapes: Vec<Shape>,
        tracks: BTreeMap<TrackId, Option<WireId>>,
        models: BTreeMap<InstanceId, String>,
        pair: [Option<(EventId, u8)>; 2],
    }

    fn shape() -> impl Strategy<Value = Shape> {
        prop_oneof![
            Just(Shape::Nothing),
            any::<u32>().prop_map(|number| Shape::One(InstanceId(number))),
            any::<(i16, char)>().prop_map(|(number, letter)| Shape::Two(number, letter)),
            (-1e9_f32..1e9, ".{0,9}").prop_map(|(far, name)| Shape::Named { far, name }),
        ]
    }

    fn everything() -> impl Strategy<Value = Everything> {
        let maps = (
            proptest::collection::btree_map(0..1000_u32, proptest::option::of(any::<u32>()), 0..200),
            proptest::collection::btree_map(any::<u32>(), ".{0,5}", 0..9),
        );
        let large = (any::<i32>(), any::<i64>(), any::<u64>(), -1e300_f64..1e300);
        let pair = proptest::array::uniform2(proptest::option::of(any::<(u32, u8)>()));
        let shapes = proptest::collection::vec(shape(), 0..200);
        (any::<(u8, i8, bool, u16)>(), large, shapes, maps, pair).prop_map(
            |(small, large, shapes, (tracks, models), pair)| Everything {
                small,
                large,
                shapes,
                tracks: (tracks.into_iter())
                    .map(|(track, wire)| (TrackId(track), wire.map(WireId)))
                    .collect(),
                models: models
                    .into_iter()
                    .map(|(model, name)| (InstanceId(model), name))
                    .collect(),
                pair: pair.map(|one| one.map(|(event, count)| (EventId(event), count))),
            },
        )
    }

    #[test]
    fn what_is_gone_goes_with_the_entry_it_is_in() {
        let part = Everything {
            small: (1, -1, true, 300),
            large: (-5, -70_000, 1 << 60, 0.5),
            shapes: vec![
                Shape::One(InstanceId(3)),
                Shape::Nothing,
                Shape::One(InstanceId(4)),
            ],
            tracks: [(TrackId(1), Some(WireId(1))), (TrackId(2), Some(WireId(2)))].into(),
            models: [
                (InstanceId(5), "gone".to_owned()),
                (InstanceId(6), "there".to_owned()),
            ]
            .into(),
            pair: [Some((EventId(7), 1)), Some((EventId(8), 1))],
        };
        let fields = [(
            "Everything",
            "small",
            postcard::to_allocvec(&(2_u8, 3_i8, false, 4_u16)).expect("it is written"),
        )];
        let found = rewrite(&part, &mut Moved, &fields).expect("it can be read back");
        let expected = Everything {
            small: (2, 3, false, 4),
            shapes: vec![Shape::Nothing, Shape::One(InstanceId(4))],
            tracks: [(TrackId(11), None), (TrackId(12), Some(WireId(2)))].into(),
            models: [(InstanceId(6), "there".to_owned())].into(),
            pair: [None, Some((EventId(8), 1))],
            ..part
        };
        assert_eq!(found, expected);
    }

    proptest! {
        /// It is the format `postcard` reads, to the byte.
        #[test]
        fn nothing_changes_where_every_number_stays(part in everything()) {
            let usual = postcard::to_allocvec(&part).expect("it is written");
            prop_assert_eq!(write(&part, &mut Same, &[]).expect("and here too"), usual);
        }
    }
}
