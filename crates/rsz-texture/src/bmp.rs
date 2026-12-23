// SPDX-License-Identifier: MPL-2.0
//! Bitmaps, read as stb_image does it (stb/stb_image.h, which the original uses): most of the bmp files of the game are
//! the small pictures of vehicles, and other readers treat the alpha of 32 bit files in another way. Run length encoding,
//! which it doesn't know, is read too.

use crate::error::{Error, Warning};
use crate::format::Container;
use crate::load::{PlainInfo, check_held};
use crate::picture::{Image, flip_rows};
use crate::pixel::Layout;

/// The header of the file and the longest of the headers of the image.
pub(crate) const HEADER_BYTES: usize = 14 + 124;

#[derive(Debug)]
pub(crate) struct Header {
    /// Where the texels start.
    offset: usize,
    /// Where the palette starts, and the bytes of its entries.
    palette: (usize, usize),
    width: u32,
    height: u32,
    /// The first row is the top one.
    top_first: bool,
    texels: Texels,
}

#[derive(Debug)]
enum Texels {
    /// Indices of 1, 4 or 8 bits.
    Palette(u32),
    /// Indices of 4 or 8 bits, packed by run length.
    Packed(u32),
    Direct(Layout, u32),
}

fn broken(what: impl Into<String>) -> Error {
    Error::BadHeader {
        container: Container::Bmp,
        what: what.into(),
    }
}

fn unsupported(what: &str) -> Error {
    Error::Unsupported {
        container: Container::Bmp,
        what: what.to_owned(),
    }
}

impl Header {
    pub fn parse(head: &[u8]) -> Result<Self, Error> {
        let bytes = |at: usize| {
            head.get(at..)
                .and_then(|rest| rest.first_chunk::<4>())
                .ok_or(Error::HeaderCutShort(Container::Bmp))
        };
        let long = |at: usize| bytes(at).map(|bytes| u32::from_le_bytes(*bytes));
        let word = |at: usize| bytes(at).map(|bytes| u32::from(u16::from_le_bytes([bytes[0], bytes[1]])));
        let offset = long(10)? as usize;
        let size = long(14)? as usize;
        let (width, height, planes, bits, compression) = match size {
            12 => (word(18)? as i32, word(20)? as i32, word(22)?, word(24)?, 0),
            40 | 52 | 56 | 108 | 124 => (
                long(18)? as i32,
                long(22)? as i32,
                word(26)?,
                word(28)?,
                long(30)?,
            ),
            other => return Err(broken(format!("an image header of {other} bytes"))),
        };
        if width <= 0 || height == 0 {
            return Err(Error::Empty {
                width: width.max(0) as u32,
                height: height.unsigned_abs(),
            });
        }
        if planes != 1 {
            return Err(broken(format!("{planes} planes, expected 1")));
        }
        let mut header_end = 14 + size;
        let masks = match (compression, bits) {
            (0, 1 | 4 | 8) | (1, 8) | (2, 4) => None,
            (0, 16) => Some([0x7c00, 0x3e0, 0x1f, 0]),
            (0, 24) => Some([0xff_0000, 0xff00, 0xff, 0]),
            (0, 32) => Some([0xff_0000, 0xff00, 0xff, 0xff00_0000]),
            (3, 16 | 32) => {
                if size == 40 {
                    header_end += 12;
                }
                let alpha = if size >= 56 { long(66)? } else { 0 };
                Some([long(54)?, long(58)?, long(62)?, alpha])
            }
            (0..=3, _) => return Err(broken(format!("{bits} bits a texel"))),
            (other, _) => return Err(unsupported(&format!("compression {other}"))),
        };
        if offset < header_end {
            return Err(broken(format!(
                "texels at {offset}, within the header of {header_end} bytes"
            )));
        }
        let texels = match masks {
            None if compression != 0 => Texels::Packed(bits),
            None => Texels::Palette(bits),
            Some(masks) => Texels::Direct(Layout::new(bits, masks).map_err(broken)?, bits),
        };
        Ok(Self {
            offset,
            palette: (header_end, if size == 12 { 3 } else { 4 }),
            width: width as u32,
            height: height.unsigned_abs(),
            top_first: height < 0,
            texels,
        })
    }

    fn palette(&self, file: &[u8], bits: u32) -> Result<Vec<[u8; 4]>, Error> {
        let (start, entry) = self.palette;
        let palette: Vec<[u8; 4]> = file
            .get(start..self.offset)
            .unwrap_or_default()
            .chunks_exact(entry)
            .take(1 << bits)
            .map(|entry| [entry[2], entry[1], entry[0], 255])
            .collect();
        if palette.is_empty() {
            return Err(broken("no palette"));
        }
        Ok(palette)
    }

    pub fn info(&self) -> PlainInfo {
        let has_alpha = matches!(&self.texels, Texels::Direct(layout, _) if layout.has_alpha());
        PlainInfo {
            width: self.width,
            height: self.height,
            has_alpha,
        }
    }
}

fn colour(palette: &[[u8; 4]], index: u32) -> [u8; 4] {
    palette.get(index as usize).copied().unwrap_or([0, 0, 0, 255])
}

/// Reads texels packed by run length. What is jumped over has the first colour of the palette, as on the screens of old.
fn read_packed(file: &[u8], header: &Header, bits: u32, warnings: &mut Vec<Warning>) -> Result<Image, Error> {
    let palette = header.palette(file, bits)?;
    let mut data = file.get(header.offset..).unwrap_or_default();
    let (width, height) = (header.width as usize, header.height as usize);
    let count = u64::from(header.width) * u64::from(header.height);
    // two bytes make 255 texels at the most
    check_held(
        header.width,
        header.height,
        count,
        (data.len() as u64 / 2).saturating_mul(255),
    )?;
    let mut rgba = colour(&palette, 0).repeat(width * height);
    let (mut x, mut y) = (0usize, 0usize);
    let mut ended = false;
    // rows and columns beyond the picture are passed over
    let mut put = |x: usize, y: usize, index: u8| {
        if x < width && y < height {
            let at = (y * width + x) * 4;
            rgba[at..at + 4].copy_from_slice(&colour(&palette, index.into()));
        }
    };
    let half = |bytes: &[u8], at: usize| {
        if bits == 8 {
            bytes[at]
        } else {
            // the first texel in the higher half of the byte
            bytes[at / 2] >> (4 * (1 - at % 2)) & 15
        }
    };
    while y < height
        && let Some((&[run, value], rest)) = data.split_first_chunk::<2>()
    {
        data = rest;
        match (run, value) {
            (0, 0) => (x, y) = (0, y + 1),
            (0, 1) => {
                ended = true;
                break;
            }
            (0, 2) => {
                let Some((&[right, up], rest)) = data.split_first_chunk::<2>() else {
                    break;
                };
                data = rest;
                (x, y) = (x + usize::from(right), y + usize::from(up));
            }
            (0, length) => {
                // texels as they are, filled up to a whole word
                let length = usize::from(length);
                let bytes = (length * bits as usize).div_ceil(8);
                let Some(texels) = data.get(..bytes) else {
                    break;
                };
                for at in 0..length {
                    put(x + at, y, half(texels, at));
                }
                x += length;
                data = data.get(bytes.next_multiple_of(2)..).unwrap_or_default();
            }
            (run, value) => {
                let pair = [value];
                for at in 0..usize::from(run) {
                    put(x + at, y, if bits == 8 { value } else { half(&pair, at % 2) });
                }
                x += usize::from(run);
            }
        }
    }
    if !ended && y < height && !(y + 1 == height && x >= width) {
        warnings.push(Warning::TexelsMissing {
            needed: count,
            found: (y * width + x.min(width)) as u64,
        });
    }
    if header.top_first {
        flip_rows(&mut rgba, width * 4);
    }
    Ok(Image {
        width: header.width,
        height: header.height,
        rgba,
    })
}

/// Reads the texels, the bottom row first. The size has been checked against the limits.
pub(crate) fn read(file: &[u8], warnings: &mut Vec<Warning>) -> Result<Image, Error> {
    let header = Header::parse(file)?;
    let (width, height) = (header.width, header.height);
    let bits = match &header.texels {
        Texels::Palette(bits) | Texels::Direct(_, bits) => *bits,
        Texels::Packed(bits) => return read_packed(file, &header, *bits, warnings),
    };
    let row = (u64::from(width) * u64::from(bits)).div_ceil(8);
    // rows are padded to four bytes, though not always the last one
    let stride = row.next_multiple_of(4);
    let needed = stride.saturating_mul(u64::from(height) - 1).saturating_add(row);
    let data = file.get(header.offset..).unwrap_or_default();
    check_held(width, height, needed, data.len() as u64)?;

    let size = width as usize * height as usize * 4;
    let mut rgba = Vec::with_capacity(size);
    let rows = data
        .chunks(stride as usize)
        .take(height as usize)
        .map(|line| &line[..line.len().min(row as usize)]);
    match &header.texels {
        Texels::Direct(layout, _) => {
            for (index, line) in rows.enumerate() {
                layout.convert(line, &mut rgba);
                rgba.resize((index + 1) * width as usize * 4, 0);
            }
            // alpha which is 0 everywhere isn't meant
            if layout.has_alpha() && rgba.as_chunks::<4>().0.iter().all(|texel| texel[3] == 0) {
                rgba.as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .for_each(|texel| texel[3] = 255);
            }
        }
        Texels::Palette(bits) => {
            let palette = header.palette(file, *bits)?;
            for (index, line) in rows.enumerate() {
                let indices = line.iter().flat_map(|&byte| {
                    // the first texel in the highest bits
                    (0..8 / bits)
                        .map(move |texel| u32::from(byte) >> (8 - bits * (texel + 1)) & ((1 << bits) - 1))
                });
                for index in indices.take(width as usize) {
                    rgba.extend(colour(&palette, index));
                }
                rgba.resize((index + 1) * width as usize * 4, 0);
            }
        }
        // read above
        Texels::Packed(_) => {}
    }
    rgba.resize(size, 0);
    if (data.len() as u64) < needed {
        warnings.push(Warning::TexelsMissing {
            needed,
            found: data.len() as u64,
        });
    }
    if header.top_first {
        flip_rows(&mut rgba, width as usize * 4);
    }
    Ok(Image { width, height, rgba })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file with an image header of 40 bytes.
    fn file(width: i32, height: i32, bits: u16, compression: u32, extra: &[u8], data: &[u8]) -> Vec<u8> {
        let mut file = b"BM".to_vec();
        file.extend([0; 8]);
        file.extend((54 + extra.len() as u32).to_le_bytes());
        file.extend(40u32.to_le_bytes());
        file.extend(width.to_le_bytes());
        file.extend(height.to_le_bytes());
        file.extend(1u16.to_le_bytes());
        file.extend(bits.to_le_bytes());
        file.extend(compression.to_le_bytes());
        file.extend([0; 20]);
        file.extend_from_slice(extra);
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
    fn colour_with_padded_rows() {
        let data = [1, 2, 3, 0, 4, 5, 6]; // the last row without its padding
        assert_eq!(
            texels(&file(1, 2, 24, 0, &[], &data)),
            [[3, 2, 1, 255], [6, 5, 4, 255]]
        );
        // a negative height: the top row first
        assert_eq!(
            texels(&file(1, -2, 24, 0, &[], &data)),
            [[6, 5, 4, 255], [3, 2, 1, 255]]
        );
    }

    #[test]
    fn alpha_of_zeros_is_not_meant() {
        assert_eq!(
            texels(&file(1, 2, 32, 0, &[], &[1, 2, 3, 0, 4, 5, 6, 0])),
            [[3, 2, 1, 255], [6, 5, 4, 255]]
        );
        assert_eq!(
            texels(&file(1, 2, 32, 0, &[], &[1, 2, 3, 0, 4, 5, 6, 7])),
            [[3, 2, 1, 0], [6, 5, 4, 7]]
        );
    }

    #[test]
    fn sixteen_bits_and_masks() {
        assert_eq!(
            texels(&file(1, 1, 16, 0, &[], &0x7c1fu16.to_le_bytes())),
            [[255, 0, 255, 255]]
        );
        let masks: Vec<u8> = [0xf800u32, 0x7e0, 0x1f]
            .iter()
            .flat_map(|mask| mask.to_le_bytes())
            .collect();
        assert_eq!(
            texels(&file(1, 1, 16, 3, &masks, &0x07e0u16.to_le_bytes())),
            [[0, 255, 0, 255]]
        );
    }

    #[test]
    fn palettes() {
        let palette = [10, 20, 30, 0, 40, 50, 60, 0];
        let (a, b) = ([30, 20, 10, 255], [60, 50, 40, 255]);
        assert_eq!(
            texels(&file(3, 1, 1, 0, &palette, &[0b0100_0000, 0, 0, 0])),
            [a, b, a]
        );
        assert_eq!(
            texels(&file(3, 1, 4, 0, &palette, &[0x10, 0x10, 0, 0])),
            [b, a, b]
        );
        assert_eq!(
            texels(&file(3, 1, 8, 0, &palette, &[1, 0, 9, 0])),
            [b, a, [0, 0, 0, 255]]
        );
    }

    #[test]
    fn run_lengths() {
        let palette = [10, 20, 30, 0, 40, 50, 60, 0];
        let (a, b) = ([30, 20, 10, 255], [60, 50, 40, 255]);
        // three of b; the next row: a, b, a as they are, with a byte to fill up; the end
        let data = [3, 1, 0, 0, 0, 3, 0, 1, 0, 0, 0, 1];
        assert_eq!(texels(&file(3, 2, 8, 1, &palette, &data)), [b, b, b, a, b, a]);
        // one to the right and one up, then more than the row holds
        let data = [0, 2, 1, 1, 9, 1, 0, 0];
        assert_eq!(texels(&file(3, 2, 8, 1, &palette, &data)), [a, a, a, a, b, b]);
        // halves of bytes, in turn
        let data = [3, 0x10, 0, 0, 0, 3, 0x01, 0x10, 0, 1];
        assert_eq!(texels(&file(3, 2, 4, 2, &palette, &data)), [b, a, b, a, b, b]);
        let mut warnings = Vec::new();
        read(&file(4, 4, 8, 1, &palette, &[4, 1, 0, 0]), &mut warnings).unwrap();
        assert_eq!(warnings, [Warning::TexelsMissing { needed: 16, found: 4 }]);
        assert!(read(&file(9999, 9999, 8, 1, &palette, &[4, 1, 0, 0]), &mut warnings).is_err());
    }

    #[test]
    fn the_old_header() {
        let mut old = b"BM".to_vec();
        old.extend([0; 8]);
        old.extend(26u32.to_le_bytes());
        old.extend(12u32.to_le_bytes());
        for word in [1u16, 1, 1, 24] {
            old.extend(word.to_le_bytes());
        }
        old.extend([1, 2, 3]);
        assert_eq!(texels(&old), [[3, 2, 1, 255]]);
    }

    #[test]
    fn faults() {
        let parse = |file: &[u8]| Header::parse(file).map(|_| ()).unwrap_err().to_string();
        assert!(parse(&file(1, 1, 8, 2, &[], &[])).contains("8 bits"));
        assert!(parse(&file(1, 1, 24, 3, &[0; 12], &[])).contains("24 bits"));
        assert!(parse(&file(0, 1, 24, 0, &[], &[])).contains("0x1"));
        assert!(parse(&file(i32::MIN, i32::MIN, 24, 0, &[], &[])).contains("2147483648"));
        let mut warnings = Vec::new();
        assert!(read(&file(30000, 30000, 24, 0, &[], &[0; 100]), &mut warnings).is_err());
        read(&file(4, 4, 24, 0, &[], &[9; 30]), &mut warnings).unwrap();
        assert_eq!(
            warnings,
            [Warning::TexelsMissing {
                needed: 48,
                found: 30
            }]
        );
    }
}
