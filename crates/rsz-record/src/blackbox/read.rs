// SPDX-License-Identifier: MPL-2.0
//! Reading a black box record by record. A file cut short, by a crash or because it is still being written, gives all its whole
//! records.

use std::io::{self, Read};

use super::record::{Decoded, HEADER_SIZE, MAGIC, RECORD_HEADER_SIZE, Record, VERSION};

/// The longest content of a record which is believed. The longest there are list all vehicles, 25 bytes each.
const LONGEST: u32 = 64 * 1024 * 1024;
/// How much is read at a time, so that a wrong length takes no more memory than there are bytes.
const PIECE: usize = 64 * 1024;

/// Why a black box can't be read.
#[derive(Debug, thiserror::Error)]
pub enum Fault {
    /// The file couldn't be read.
    #[error("the black box can't be read: {0}")]
    Io(#[from] io::Error),
    /// It doesn't begin as a black box.
    #[error("not a black box: it doesn't begin with EU07BBX")]
    NotABlackBox,
    /// It is of another version.
    #[error("a black box of version {0}, version {VERSION} was expected")]
    Version(u16),
    /// A length which can't be.
    #[error(
        "the record at byte {at} says it has {length} bytes, more than {LONGEST}: the file is damaged from there on"
    )]
    Damaged {
        /// Where the record begins.
        at: u64,
        /// What it says.
        length: u32,
    },
}

/// What was read.
// nearly all of them are records, and only one is held at a time: a box would only cost
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// A record.
    Record(Record),
    /// A record of a kind this version doesn't know.
    Unknown {
        /// The code of its kind.
        code: u8,
    },
    /// A record shorter than its kind is, or with a time which is none.
    Malformed {
        /// The code of its kind.
        code: u8,
    },
}

/// Gives the records of a black box one by one.
#[derive(Debug)]
pub struct RecordReader<R> {
    input: R,
    offset: u64,
    content: Vec<u8>,
}

impl<R: Read> RecordReader<R> {
    /// Reads the header. `None` if there isn't even a whole header yet.
    pub fn new(mut input: R) -> Result<Option<Self>, Fault> {
        let mut header = Vec::with_capacity(HEADER_SIZE);
        input.by_ref().take(HEADER_SIZE as u64).read_to_end(&mut header)?;
        let magic = header.get(..MAGIC.len()).unwrap_or(&header);
        if !MAGIC.starts_with(magic) {
            return Err(Fault::NotABlackBox);
        }
        let Some(&[low, high]) = header.get(8..10).filter(|_| header.len() == HEADER_SIZE) else {
            return Ok(None);
        };
        let version = u16::from_le_bytes([low, high]);
        if version != VERSION {
            return Err(Fault::Version(version));
        }
        Ok(Some(Self::from_offset(input, HEADER_SIZE as u64)))
    }

    /// Goes on from where another reader stopped: `input` has to stand at this [`offset`](Self::offset) of the file.
    pub fn from_offset(input: R, offset: u64) -> Self {
        Self {
            input,
            offset,
            content: Vec::new(),
        }
    }

    /// The bytes read so far: the header and whole records.
    pub fn offset(&self) -> u64 {
        self.offset
    }

    /// The next record. `None` at the end, or when the rest isn't a whole record: it may still be written.
    pub fn next_item(&mut self) -> Result<Option<Item>, Fault> {
        let mut head = [0; RECORD_HEADER_SIZE];
        if !fill(&mut self.input, &mut head)? {
            return Ok(None);
        }
        let [code, length @ ..] = head;
        let length = u32::from_le_bytes(length);
        if length > LONGEST {
            return Err(Fault::Damaged {
                at: self.offset,
                length,
            });
        }
        let length = length as usize;
        self.content.clear();
        while self.content.len() < length {
            let from = self.content.len();
            self.content.resize(length.min(from + PIECE), 0);
            if !fill(&mut self.input, self.content.get_mut(from..).unwrap_or_default())? {
                return Ok(None);
            }
        }
        self.offset += (RECORD_HEADER_SIZE + length) as u64;
        Ok(Some(match Record::decode(code, &self.content) {
            Decoded::Known(record) if record.time().is_none_or(f64::is_finite) => Item::Record(record),
            Decoded::Known(_) | Decoded::Short => Item::Malformed { code },
            Decoded::Unknown => Item::Unknown { code },
        }))
    }
}

/// Fills the place, or tells that there wasn't enough.
fn fill(input: &mut impl Read, place: &mut [u8]) -> io::Result<bool> {
    match input.read_exact(place) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Ok(false),
        Err(error) => Err(error),
    }
}
