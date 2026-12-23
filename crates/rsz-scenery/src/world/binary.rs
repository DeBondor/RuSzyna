// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/worldsourcebinary.cpp
//! The binary files of packages: a head of 24 bytes, then the fields, packed with zstd.

use rayon::prelude::*;
use rsz_text::decode;

use super::Error;

const MAGIC: [u8; 4] = *b"EU07";
const HEAD: usize = 24;
const OLDEST: u32 = 5;
/// The version which has the uses of templates as records.
pub(super) const WITH_INSTANCES: u32 = 6;
const NEWEST: u32 = 6;

/// Whatever is packed is unpacked up to this size. Anything larger may not be more than [`MAX_RATIO`] times its size in the
/// file: no text of a scenery is, and a few bytes which claim to be gigabytes always are.
const SMALL: u64 = 1 << 26;
const MAX_RATIO: u64 = 2000;
/// The most one frame may have. The original puts 1 MiB in each.
const FRAME: u64 = 1 << 30;

/// What a binary file is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Kind {
    /// `package.eu07`: the head of a package.
    Package,
    /// The runs of one region of a package.
    Region,
    /// A file kept for the time when it isn't there.
    File,
    /// A scenario, with its packages in place of what they stand for.
    Scenario,
    /// The definition of a template.
    Template,
}

impl Kind {
    const ALL: [(Self, [u8; 4]); 5] = [
        (Self::Package, *b"ESPK"),
        (Self::Region, *b"ESRG"),
        (Self::File, *b"ESFL"),
        (Self::Scenario, *b"ESSC"),
        (Self::Template, *b"ESPF"),
    ];

    /// What the file is by its head. `None` if it is no binary file of a package: a text, or a cache of the original.
    pub fn of(bytes: &[u8]) -> Option<Self> {
        let found = bytes.strip_prefix(&MAGIC)?.first_chunk()?;
        let kind = Self::ALL.iter().find(|(_, mark)| mark == found)?;
        Some(kind.0)
    }
}

/// Whether the file is in the binary form, of whatever kind.
pub(super) fn is_binary(bytes: &[u8]) -> bool {
    bytes.starts_with(&MAGIC)
}

/// Unpacks a file of the kind. Gives its version and its fields.
pub(super) fn unpack(bytes: &[u8], kind: Kind) -> Result<(u32, Vec<u8>), Error> {
    if !is_binary(bytes) || bytes.len() < HEAD {
        return Err(Error::NotBinary);
    }
    if Kind::of(bytes) != Some(kind) {
        return Err(Error::OtherKind);
    }
    let (head, packed) = bytes.split_at(HEAD);
    let mut head = Fields(&head[8..]);
    let (version, _, size) = (head.u32()?, head.u32()?, head.u64()?);
    if version > NEWEST {
        return Err(Error::Newer {
            version,
            known: NEWEST,
        });
    }
    if version < OLDEST {
        return Err(Error::UnknownVersion(version));
    }
    Ok((version, unzstd(packed, size).ok_or(Error::Packed)?))
}

/// Unpacks frames of zstd which have so many bytes together.
fn unzstd(packed: &[u8], size: u64) -> Option<Vec<u8>> {
    let frames = split_frames(packed)?;
    let bound = frames
        .iter()
        .try_fold(0_u64, |sum, frame| sum.checked_add(frame.most))?;
    if size > bound || (size > SMALL && size / MAX_RATIO > packed.len() as u64) {
        return None;
    }
    let unpacked: Option<Vec<Vec<u8>>> = frames.par_iter().map(|frame| frame.unpack(size)).collect();
    let unpacked = unpacked?;
    let total: u64 = unpacked.iter().map(|part| part.len() as u64).sum();
    (total == size).then(|| match <[Vec<u8>; 1]>::try_from(unpacked) {
        Ok([only]) => only,
        Err(parts) => parts.concat(),
    })
}

struct Frame<'f> {
    bytes: &'f [u8],
    /// How much it has: exactly that if its head says so.
    most: u64,
    exact: bool,
}

/// Goes from block to block, without unpacking, to find where each of the frames ends.
fn split_frames(mut packed: &[u8]) -> Option<Vec<Frame<'_>>> {
    const BLOCK: u64 = 1 << 17;
    let mut frames = Vec::new();
    while !packed.is_empty() {
        let mut rest = packed;
        let mut take = |count: usize| {
            let (taken, left) = rest.split_at_checked(count)?;
            rest = left;
            Some(taken)
        };
        let magic = u32::from_le_bytes(*take(4)?.first_chunk()?);
        if magic & 0xFFFF_FFF0 == 0x184D_2A50 {
            // something of another program, to be passed over
            let size = u32::from_le_bytes(*take(4)?.first_chunk()?);
            take(size as usize)?;
            packed = rest;
            continue;
        }
        if magic != 0xFD2F_B528 {
            return None;
        }
        let descriptor = *take(1)?.first()?;
        let single = descriptor & 0x20 != 0;
        let with_checksum = descriptor & 0x04 != 0;
        take(usize::from(!single) + [0, 1, 2, 4][usize::from(descriptor & 3)])?;
        let content = match descriptor >> 6 {
            0 if single => Some(u64::from(*take(1)?.first()?)),
            0 => None,
            1 => Some(u64::from(u16::from_le_bytes(*take(2)?.first_chunk()?)) + 256),
            2 => Some(u64::from(u32::from_le_bytes(*take(4)?.first_chunk()?))),
            _ => Some(u64::from_le_bytes(*take(8)?.first_chunk()?)),
        };
        let mut blocks = 0;
        loop {
            let head = take(3)?;
            let head = u32::from_le_bytes([head[0], head[1], head[2], 0]);
            let size = match head >> 1 & 3 {
                // a byte to be repeated
                1 => 1,
                0 | 2 => head >> 3,
                _ => return None,
            };
            take(size as usize)?;
            blocks += 1;
            if head & 1 != 0 {
                break;
            }
        }
        if with_checksum {
            take(4)?;
        }
        frames.push(Frame {
            bytes: &packed[..packed.len() - rest.len()],
            most: content.unwrap_or(blocks * BLOCK),
            exact: content.is_some(),
        });
        packed = rest;
    }
    Some(frames)
}

impl Frame<'_> {
    fn unpack(&self, size: u64) -> Option<Vec<u8>> {
        use std::io::Read;

        if self.most > size && self.exact || self.most.min(size) > FRAME {
            return None;
        }
        let limit = self.most.min(size);
        let mut source = self.bytes;
        let mut decoder = ruzstd::decoding::StreamingDecoder::new(&mut source).ok()?;
        let mut unpacked = Vec::with_capacity(limit.min(1 << 20) as usize);
        // one byte more than there may be, so that a frame which has more is found out
        let read = decoder.by_ref().take(limit + 1).read_to_end(&mut unpacked);
        let decoder = decoder.into_frame_decoder();
        let length = unpacked.len() as u64;
        let fits = if self.exact {
            length == self.most
        } else {
            length <= limit
        };
        let whole = read.is_ok() && fits && decoder.is_finished() && source.is_empty();
        let sum = decoder.get_checksum_from_data();
        (whole && (sum.is_none() || sum == decoder.get_calculated_checksum())).then_some(unpacked)
    }
}

/// Takes the fields one after another. All numbers are little-endian.
#[derive(Clone, Copy)]
pub(super) struct Fields<'f>(pub &'f [u8]);

impl<'f> Fields<'f> {
    fn take(&mut self, count: usize) -> Result<&'f [u8], Error> {
        let (taken, rest) = self.0.split_at_checked(count).ok_or(Error::Fields)?;
        self.0 = rest;
        Ok(taken)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        self.take(N)?.try_into().map_err(|_| Error::Fields)
    }

    pub fn u8(&mut self) -> Result<u8, Error> {
        Ok(self.array::<1>()?[0])
    }

    /// A number which is a truth value: anything but 0 is true.
    pub fn flag(&mut self) -> Result<bool, Error> {
        Ok(self.u8()? != 0)
    }

    pub fn u32(&mut self) -> Result<u32, Error> {
        self.array().map(u32::from_le_bytes)
    }

    pub fn u64(&mut self) -> Result<u64, Error> {
        self.array().map(u64::from_le_bytes)
    }

    pub fn floats(&mut self) -> Result<[f32; 3], Error> {
        let mut float = || self.array().map(f32::from_le_bytes);
        Ok([float()?, float()?, float()?])
    }

    pub fn doubles(&mut self) -> Result<[f64; 3], Error> {
        let mut double = || self.array().map(f64::from_le_bytes);
        Ok([double()?, double()?, double()?])
    }

    /// The bytes of a text, in the encoding they had in their file.
    pub fn text(&mut self) -> Result<&'f [u8], Error> {
        let length = self.u64()?;
        self.take(usize::try_from(length).map_err(|_| Error::Fields)?)
    }

    /// A name, decoded.
    pub fn name(&mut self) -> Result<String, Error> {
        self.text().map(|text| decode(text).into_owned())
    }

    /// So many things. Each has to take something, so that a count alone can't make it long.
    pub fn many<T>(
        &mut self,
        count: u64,
        mut read: impl FnMut(&mut Self) -> Result<T, Error>,
    ) -> Result<Vec<T>, Error> {
        let mut found = Vec::new();
        for _ in 0..count {
            found.push(read(self)?);
        }
        Ok(found)
    }

    /// Nothing may be left.
    pub fn end(self) -> Result<(), Error> {
        self.0.is_empty().then_some(()).ok_or(Error::Fields)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_are_little_endian_and_end_where_they_say() {
        let bytes = b"\xAB\x04\x03\x02\x01\x08\x07\x06\x05\x04\x03\x02\x01\x02\0\0\0\0\0\0\0ab";
        let mut fields = Fields(bytes);
        assert_eq!(fields.u8().unwrap(), 0xAB);
        assert_eq!(fields.u32().unwrap(), 0x0102_0304);
        assert_eq!(fields.u64().unwrap(), 0x0102_0304_0506_0708);
        assert_eq!(fields.text().unwrap(), b"ab");
        assert!(fields.end().is_ok());
        assert!(fields.u32().is_err());
        // a text longer than what is left
        assert!(Fields(b"\x64\0\0\0\0\0\0\0short").text().is_err());
        assert!(Fields(&[0xFF; 12]).text().is_err());
        assert!(Fields(&[0; 9]).many(u64::MAX, |fields| fields.u32()).is_err());
    }

    #[test]
    fn kinds_are_told_by_the_head() {
        assert_eq!(Kind::of(b"EU07ESSC\x05\0\0\0"), Some(Kind::Scenario));
        assert_eq!(Kind::of(b"EU07LOGI\x05\0\0\0"), None);
        assert_eq!(Kind::of(b"// the source of a map"), None);
        assert!(matches!(
            unpack(b"EU07ESSC", Kind::Scenario),
            Err(Error::NotBinary)
        ));
    }
}
