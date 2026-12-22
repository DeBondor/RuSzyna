// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/Texture.cpp (load_TGA)

use crate::error::{Error, Warning};
use crate::format::Container;
use crate::load::{PlainInfo, check_held};
use crate::picture::{Image, flip_rows};

pub(crate) const HEADER_BYTES: usize = 18;

/// What a tga file starts with.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Header {
    /// Bytes between the header and the colour map.
    id_bytes: u8,
    map: Option<Map>,
    kind: Kind,
    packed: bool,
    width: u16,
    height: u16,
    /// Of a texel, or of an index into the colour map.
    bits: u8,
    descriptor: u8,
}

#[derive(Clone, Copy, Debug)]
struct Map {
    first: u16,
    count: u16,
    bits: u8,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Mapped,
    Colour,
    Grey,
}

fn broken(what: String) -> Error {
    Error::BadHeader {
        container: Container::Tga,
        what,
    }
}

impl Header {
    pub fn parse(head: &[u8]) -> Result<Self, Error> {
        let Some(head) = head.first_chunk::<HEADER_BYTES>() else {
            return Err(Error::HeaderCutShort(Container::Tga));
        };
        let word = |at: usize| u16::from_le_bytes([head[at], head[at + 1]]);
        let (kind, packed) = match head[2] {
            1 => (Kind::Mapped, false),
            2 => (Kind::Colour, false),
            3 => (Kind::Grey, false),
            9 => (Kind::Mapped, true),
            10 => (Kind::Colour, true),
            11 => (Kind::Grey, true),
            other => {
                return Err(broken(format!(
                    "image type {other}, expected 1, 2, 3, 9, 10 or 11"
                )));
            }
        };
        let bits = head[16];
        let known = match kind {
            Kind::Mapped => matches!(bits, 8 | 16),
            // grey is also written as a colour image of 8 bits
            Kind::Colour => matches!(bits, 8 | 15 | 16 | 24 | 32),
            Kind::Grey => matches!(bits, 8 | 16),
        };
        if !known {
            return Err(broken(format!(
                "{bits} bits a texel in an image of type {}",
                head[2]
            )));
        }
        let map = match head[1] {
            0 => None,
            1 => Some(Map {
                first: word(3),
                count: word(5),
                bits: head[7],
            }),
            other => return Err(broken(format!("colour map type {other}, expected 0 or 1"))),
        };
        if kind == Kind::Mapped && !map.is_some_and(|map| matches!(map.bits, 15 | 16 | 24 | 32)) {
            return Err(broken(
                "an image with a colour map without a usable one".to_owned(),
            ));
        }
        let (width, height) = (word(12), word(14));
        if width == 0 || height == 0 {
            return Err(Error::Empty {
                width: width.into(),
                height: height.into(),
            });
        }
        Ok(Self {
            id_bytes: head[0],
            map,
            kind,
            packed,
            width,
            height,
            bits,
            descriptor: head[17],
        })
    }

    /// The bits of the descriptor which say how many of a texel are alpha. Only 16 bit texels are judged by them: files of
    /// 32 bits often leave them 0 and are taken to have alpha, as in the original.
    fn has_alpha_bit(&self) -> bool {
        self.descriptor & 15 == 1
    }

    pub fn info(&self) -> PlainInfo {
        let colour_bits = match (self.kind, self.map) {
            (Kind::Mapped, Some(map)) => map.bits,
            _ => self.bits,
        };
        let has_alpha = match colour_bits {
            32 => true,
            16 if self.kind == Kind::Grey => true,
            16 => self.has_alpha_bit(),
            _ => false,
        };
        PlainInfo {
            width: self.width.into(),
            height: self.height.into(),
            has_alpha,
        }
    }

    fn colour(&self, bytes: &[u8]) -> [u8; 4] {
        match *bytes {
            [grey] => [grey, grey, grey, 255],
            [grey, alpha] if self.kind == Kind::Grey => [grey, grey, grey, alpha],
            [low, high] => {
                let value = u16::from_le_bytes([low, high]);
                let channel = |shift: u32| {
                    let value = (value >> shift & 31) as u8;
                    value << 3 | value >> 2
                };
                let alpha = if self.has_alpha_bit() && value >> 15 == 0 {
                    0
                } else {
                    255
                };
                [channel(10), channel(5), channel(0), alpha]
            }
            [blue, green, red] => [red, green, blue, 255],
            [blue, green, red, alpha] => [red, green, blue, alpha],
            _ => [0; 4],
        }
    }
}

/// Reads the texels, the bottom row first. The size has been checked against the limits.
pub(crate) fn read(file: &[u8], warnings: &mut Vec<Warning>) -> Result<Image, Error> {
    let header = Header::parse(file)?;
    let (width, height) = (u32::from(header.width), u32::from(header.height));
    let mut start = HEADER_BYTES + usize::from(header.id_bytes);
    let mut map = Vec::new();
    if let Some(entries) = header.map {
        let size = usize::from(entries.bits).div_ceil(8);
        let end = start + usize::from(entries.count) * size;
        if header.kind == Kind::Mapped {
            let bytes = file
                .get(start..end)
                .ok_or(Error::HeaderCutShort(Container::Tga))?;
            map.extend(bytes.chunks_exact(size).map(|entry| header.colour(entry)));
        }
        start = end;
    }
    let data = file.get(start..).unwrap_or_default();
    let size = usize::from(header.bits).div_ceil(8);
    let texel = |bytes: &[u8]| -> [u8; 4] {
        let Some(entries) = header.map.filter(|_| header.kind == Kind::Mapped) else {
            return header.colour(bytes);
        };
        let index = bytes
            .iter()
            .rev()
            .fold(0, |index, &byte| index << 8 | usize::from(byte));
        // an index outside of the map is a fault of the file, shown as transparent black
        index
            .checked_sub(usize::from(entries.first))
            .and_then(|index| map.get(index))
            .copied()
            .unwrap_or_default()
    };

    let count = u64::from(width) * u64::from(height);
    let needed = count * size as u64;
    // what the data can hold at the very most: a packet makes 128 texels of one
    let held = if header.packed {
        data.len() as u64 / (size as u64 + 1) * 128 * size as u64
    } else {
        data.len() as u64
    };
    check_held(width, height, needed, held)?;
    let count = count as usize;
    let mut rgba: Vec<u8> = Vec::with_capacity(count * 4);
    if header.packed {
        // a packet is cut at the end of the image, and the reading stops at the end of the file
        let mut rest = data;
        while rgba.len() < count * 4
            && let Some((&packet, after)) = rest.split_first()
        {
            let left = count - rgba.len() / 4;
            let length = (usize::from(packet & 127) + 1).min(left);
            if packet & 128 != 0 {
                let Some((colour, after)) = after.split_at_checked(size) else {
                    break;
                };
                let colour = texel(colour);
                rgba.extend(std::iter::repeat_n(colour, length).flatten());
                rest = after;
            } else {
                let length = length.min(after.len() / size);
                if length == 0 {
                    break;
                }
                let (texels, after) = after.split_at(length * size);
                rgba.extend(texels.chunks_exact(size).flat_map(texel));
                rest = after;
            }
        }
    } else {
        rgba.extend(data.chunks_exact(size).take(count).flat_map(texel));
    }
    let read = (rgba.len() / 4 * size) as u64;
    if read < needed {
        check_held(width, height, needed, read)?;
        warnings.push(Warning::TexelsMissing { needed, found: read });
        rgba.resize(count * 4, 0);
    }
    // The first row is the bottom one, unless this bit is set. The bit 0x10, for texels from the right to the left, is not
    // looked at by the original either.
    if header.descriptor & 0x20 != 0 {
        flip_rows(&mut rgba, width as usize * 4);
    }
    Ok(Image { width, height, rgba })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(kind: u8, bits: u8, descriptor: u8, width: u16, height: u16, data: &[u8]) -> Vec<u8> {
        let mut file = vec![0; HEADER_BYTES];
        file[2] = kind;
        file[12..14].copy_from_slice(&width.to_le_bytes());
        file[14..16].copy_from_slice(&height.to_le_bytes());
        file[16] = bits;
        file[17] = descriptor;
        file.extend_from_slice(data);
        file
    }

    fn texels(file: &[u8]) -> Vec<[u8; 4]> {
        let mut warnings = Vec::new();
        let image = read(file, &mut warnings).unwrap();
        assert_eq!(warnings, []);
        image.rgba.as_chunks().0.to_vec()
    }

    #[test]
    fn plain_colour_of_every_depth() {
        assert_eq!(
            texels(&file(2, 24, 0, 1, 2, &[1, 2, 3, 4, 5, 6])),
            [[3, 2, 1, 255], [6, 5, 4, 255]]
        );
        assert_eq!(
            texels(&file(2, 32, 8, 1, 2, &[1, 2, 3, 4, 5, 6, 7, 8])),
            [[3, 2, 1, 4], [7, 6, 5, 8]]
        );
        assert_eq!(
            texels(&file(2, 8, 0, 2, 1, &[9, 200])),
            [[9, 9, 9, 255], [200, 200, 200, 255]]
        );
        // red, and blue without the alpha bit
        let words = [0xfc00u16.to_le_bytes(), 0x001fu16.to_le_bytes()].concat();
        assert_eq!(
            texels(&file(2, 16, 0, 2, 1, &words)),
            [[255, 0, 0, 255], [0, 0, 255, 255]]
        );
        assert_eq!(
            texels(&file(2, 16, 1, 2, 1, &words)),
            [[255, 0, 0, 255], [0, 0, 255, 0]]
        );
        assert_eq!(texels(&file(3, 8, 0, 1, 1, &[77])), [[77, 77, 77, 255]]);
        assert_eq!(texels(&file(3, 16, 8, 1, 1, &[77, 5])), [[77, 77, 77, 5]]);
    }

    #[test]
    fn top_origin_is_turned_over() {
        assert_eq!(
            texels(&file(2, 8, 0x20, 1, 3, &[1, 2, 3])),
            texels(&file(2, 8, 0, 1, 3, &[3, 2, 1]))
        );
    }

    #[test]
    fn packets() {
        // three times one colour, two others; the last packet is longer than the image
        let data = [0x82, 1, 2, 3, 0x03, 4, 5, 6, 7, 8, 9, 0, 0, 0, 0, 0, 0];
        let found = texels(&file(10, 24, 0, 5, 1, &data));
        assert_eq!(
            found,
            [
                [3, 2, 1, 255],
                [3, 2, 1, 255],
                [3, 2, 1, 255],
                [6, 5, 4, 255],
                [9, 8, 7, 255]
            ]
        );
        assert_eq!(texels(&file(11, 8, 0, 4, 1, &[0xff, 6])), [[6, 6, 6, 255]; 4]);
    }

    #[test]
    fn colour_maps() {
        for (kind, data) in [(1, &[5u8, 6, 9][..]), (9, &[0x02, 5, 6, 9][..])] {
            let mut mapped = file(kind, 8, 0, 3, 1, &[]);
            mapped[0] = 2; // two bytes of a name
            mapped[1] = 1;
            mapped[3] = 5; // the first index
            mapped[5] = 2; // entries
            mapped[7] = 24;
            mapped.extend_from_slice(b"id");
            mapped.extend_from_slice(&[1, 2, 3, 4, 5, 6]);
            mapped.extend_from_slice(data);
            assert_eq!(texels(&mapped), [[3, 2, 1, 255], [6, 5, 4, 255], [0; 4]]);
        }
    }

    #[test]
    fn a_file_cut_short_keeps_what_it_has() {
        for (kind, data) in [(2, &[1u8, 2, 3][..]), (10, &[0x02, 1, 2, 3][..])] {
            let mut warnings = Vec::new();
            let image = read(&file(kind, 8, 0, 4, 1, data), &mut warnings).unwrap();
            assert_eq!(image.rgba[8..], [3, 3, 3, 255, 0, 0, 0, 0]);
            assert_eq!(warnings, [Warning::TexelsMissing { needed: 4, found: 3 }]);
            let error = read(&file(kind, 8, 0, 8, 1, data), &mut warnings).unwrap_err();
            assert!(matches!(error, Error::DataCutShort { .. }), "{error}");
        }
    }

    #[test]
    fn broken_headers() {
        for (kind, bits) in [(0, 24), (32, 24), (2, 12), (1, 8), (3, 24)] {
            assert!(
                Header::parse(&file(kind, bits, 0, 1, 1, &[0; 8])).is_err(),
                "{kind} {bits}"
            );
        }
        assert!(matches!(Header::parse(&[0; 17]), Err(Error::HeaderCutShort(_))));
        assert!(matches!(
            Header::parse(&file(2, 24, 0, 0, 5, &[])),
            Err(Error::Empty { .. })
        ));
    }
}
