// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/ktx2.cpp, model/Texture.cpp (load_KTX, load_KTX2)
//! The files of Khronos: `.ktx2` with the levels stored as they are or packed with zstd, and the older `.ktx`, of which
//! the original takes only ETC2.
//!
//! A file which is wrong in any place is refused, as in the original: these come from tools of today, there are no old
//! ones to be lenient with. What a level unpacks to is known before it is unpacked, and never more than
//! [`Options::max_pixels`] allows.

use std::io::{Read, Seek};

use ruzstd::decoding::FrameDecoder;

use crate::alpha::bc7_has_alpha;
use crate::decode;
use crate::error::{Error, Warning};
use crate::etc2;
use crate::flip;
use crate::format::{Container, PixelFormat, Shape};
use crate::load::{Options, Source, check_size};
use crate::mip::{extent, full_chain, halve};
use crate::texture::{Texture, TextureInfo, append_chain};

/// The first bytes of a ktx2 file.
pub(crate) const KTX2: &[u8; 12] = b"\xabKTX 20\xbb\r\n\x1a\n";
/// The first bytes of a ktx file.
pub(crate) const KTX: &[u8; 12] = b"\xabKTX 11\xbb\r\n\x1a\n";

/// The bytes of a ktx2 file before the index of the levels, and of each entry of it.
const KTX2_HEADER: u64 = 80;
const KTX2_ENTRY: u64 = 24;
/// The bytes of a ktx file before the key and value data.
const KTX_HEADER: u64 = 64;
/// More levels than an image of 2^31 texels has: a broken file.
const MAX_LEVELS: u32 = 32;
/// The key and value data are a few short entries; more than this is a broken file.
const MAX_KEY_VALUE_BYTES: u32 = 1 << 20;
/// The largest window of an encoder at its usual levels. A frame which asks for more must be of a larger image.
const USUAL_WINDOW: u64 = 1 << 23;

/// How the texels are in the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Texels {
    Blocks(PixelFormat),
    Rgba,
    Bgra,
    Etc(etc2::Kind),
}

impl Texels {
    fn level_bytes(self, width: u32, height: u32) -> u64 {
        match self {
            Self::Blocks(format) => format.level_bytes(width, height),
            Self::Rgba | Self::Bgra => PixelFormat::Rgba8.level_bytes(width, height),
            Self::Etc(kind) => {
                u64::from(width.div_ceil(4)) * u64::from(height.div_ceil(4)) * u64::from(kind.block_bytes())
            }
        }
    }

    /// Whether the texture is a translucent one. Nothing when only the blocks can tell.
    fn has_alpha(self) -> Option<bool> {
        match self {
            Self::Blocks(PixelFormat::Bc7) => None,
            Self::Blocks(format) => Some(matches!(format, PixelFormat::Bc2 | PixelFormat::Bc3)),
            Self::Rgba | Self::Bgra => Some(true),
            Self::Etc(kind) => Some(kind == etc2::Kind::Rgba),
        }
    }
}

/// The values of `VkFormat` which are read, and whether they say the colour is sRGB.
fn vulkan_format(number: u32) -> Option<(Texels, bool)> {
    use PixelFormat::*;
    Some(match number {
        37 | 43 => (Texels::Rgba, number == 43),
        44 | 50 => (Texels::Bgra, number == 50),
        // without and with an alpha of one bit, which the alpha test cuts out
        131..=134 => (Texels::Blocks(Bc1), number.is_multiple_of(2)),
        135 | 136 => (Texels::Blocks(Bc2), number == 136),
        137 | 138 => (Texels::Blocks(Bc3), number == 138),
        139 => (Texels::Blocks(Bc4), false),
        140 => (Texels::Blocks(Bc4Signed), false),
        141 => (Texels::Blocks(Bc5), false),
        142 => (Texels::Blocks(Bc5Signed), false),
        143 => (Texels::Blocks(Bc6h), false),
        144 => (Texels::Blocks(Bc6hSigned), false),
        145 | 146 => (Texels::Blocks(Bc7), number == 146),
        _ => return None,
    })
}

/// The internal formats of OpenGL which are read of a ktx file.
fn opengl_format(number: u32) -> Option<(Texels, bool)> {
    use etc2::Kind::*;
    Some(match number {
        // ETC1 is a part of ETC2
        0x8d64 | 0x9274 => (Texels::Etc(Rgb), false),
        0x9275 => (Texels::Etc(Rgb), true),
        0x9276 | 0x9277 => (Texels::Etc(Punchthrough), number == 0x9277),
        0x9278 | 0x9279 => (Texels::Etc(Rgba), number == 0x9279),
        _ => return None,
    })
}

struct StoredLevel {
    width: u32,
    height: u32,
    /// Where in the file it is, and how many bytes it takes there.
    start: u64,
    stored: u64,
    /// Its bytes once unpacked.
    bytes: u64,
}

/// What a header says, before the options are looked at.
struct Header {
    container: Container,
    texels: Texels,
    srgb: bool,
    width: u32,
    height: u32,
    packed: bool,
    /// Whether the first row is said to be the top one.
    top_first: Option<bool>,
    levels: Vec<StoredLevel>,
}

/// What is to be read of a file and what it becomes.
pub(crate) struct Plan {
    pub info: TextureInfo,
    pub warnings: Vec<Warning>,
    texels: Texels,
    packed: bool,
    levels: Vec<StoredLevel>,
    /// The rows are to be put into the reverse order.
    flip: bool,
    /// The texture begins with the top row all the same: its blocks can't be turned over.
    pub upside_down: bool,
    /// All the levels are too large: the last one is to be scaled down.
    shrink: bool,
}

fn broken(container: Container, what: impl Into<String>) -> Error {
    Error::BadHeader {
        container,
        what: what.into(),
    }
}

fn unsupported(container: Container, what: impl Into<String>) -> Error {
    Error::Unsupported {
        container,
        what: what.into(),
    }
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    let bytes = bytes.get(at..)?.first_chunk::<4>()?;
    Some(u32::from_le_bytes(*bytes))
}

fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    let bytes = bytes.get(at..)?.first_chunk::<8>()?;
    Some(u64::from_le_bytes(*bytes))
}

/// The value of a key in the key and value data. After a broken entry nothing is trusted.
fn value_of<'a>(mut data: &'a [u8], wanted: &[u8]) -> Option<&'a [u8]> {
    loop {
        let length = u32_at(data, 0)? as usize;
        let rest = &data[4..];
        let entry = rest.get(..length)?;
        let end = entry.iter().position(|&byte| byte == 0);
        if let Some(end) = end
            && &entry[..end] == wanted
        {
            return Some(&entry[end + 1..]);
        }
        // each entry is padded to four bytes
        data = rest.get(length.next_multiple_of(4)..)?;
    }
}

/// Whether the first row is the top one, by the orientation a file states: `rd` or `ru` in ktx2, `S=r,T=d` in ktx.
fn top_first(container: Container, data: &[u8]) -> Option<bool> {
    let value = value_of(data, b"KTXorientation")?;
    let letter = match container {
        Container::Ktx2 => *value.get(1)?,
        _ => {
            let at = value.windows(2).position(|pair| pair == b"T=")?;
            *value.get(at + 2)?
        }
    };
    match letter {
        b'd' => Some(true),
        b'u' => Some(false),
        _ => None,
    }
}

/// The key and value data; what can't be read is taken for none, since nothing in it is needed.
fn key_values<R: Read + Seek>(source: &mut Source<R>, start: u64, length: u32) -> Vec<u8> {
    let mut data = Vec::new();
    let end = start.saturating_add(length.into());
    if length <= MAX_KEY_VALUE_BYTES && end <= source.bytes && source.part(start..end, &mut data).is_err() {
        data.clear();
    }
    data
}

fn check_shape(
    container: Container,
    [width, height, depth, layers, faces, levels]: [u32; 6],
) -> Result<(), Error> {
    if width == 0 || height == 0 {
        return Err(Error::Empty { width, height });
    }
    if depth > u32::from(container == Container::Ktx) {
        return Err(unsupported(container, "a volume texture"));
    }
    if layers > 1 {
        return Err(unsupported(container, "an array of textures"));
    }
    if faces != 1 {
        return Err(unsupported(container, "a cube map"));
    }
    if levels > MAX_LEVELS {
        return Err(broken(container, format!("{levels} mip levels")));
    }
    Ok(())
}

impl Header {
    fn ktx2<R: Read + Seek>(source: &mut Source<R>) -> Result<Self, Error> {
        let container = Container::Ktx2;
        let head = source
            .head
            .first_chunk::<{ KTX2_HEADER as usize }>()
            .ok_or(Error::HeaderCutShort(container))?;
        let word = |at: usize| u32_at(head, at).unwrap_or(0);
        let (width, height, count) = (word(20), word(24), word(40));
        check_shape(container, [width, height, word(28), word(32), word(36), count])?;
        let (format, scheme) = (word(12), word(44));
        let (key_start, key_length) = (word(56), word(60));
        let packed = match scheme {
            0 => false,
            2 => true,
            1 => return Err(unsupported(container, "basis universal (BasisLZ)")),
            other => return Err(unsupported(container, format!("the supercompression {other}"))),
        };
        let (texels, srgb) = vulkan_format(format).ok_or_else(|| {
            unsupported(
                container,
                if format == 0 {
                    "basis universal, or a format which isn't stated,".to_owned()
                } else {
                    format!("the Vulkan format {format}")
                },
            )
        })?;

        let count = count.max(1);
        let mut index = Vec::new();
        let end = KTX2_HEADER + u64::from(count) * KTX2_ENTRY;
        if end > source.bytes {
            return Err(Error::HeaderCutShort(container));
        }
        source.part(KTX2_HEADER..end, &mut index)?;
        let mut levels = Vec::with_capacity(count as usize);
        for (level, entry) in index.as_chunks::<{ KTX2_ENTRY as usize }>().0.iter().enumerate() {
            let number = |at: usize| u64_at(entry, at).unwrap_or(0);
            let (start, stored, unpacked) = (number(0), number(8), number(16));
            if start.checked_add(stored).is_none_or(|end| end > source.bytes) {
                return Err(broken(
                    container,
                    format!("the mip level {level} is past the end of the file"),
                ));
            }
            let (width, height) = (extent(width, level as u32), extent(height, level as u32));
            let bytes = texels.level_bytes(width, height);
            // the size the file gives is the one the level is unpacked to, so it has to be the right one
            let whole = if packed {
                unpacked == bytes
            } else {
                stored >= bytes
            };
            if !whole {
                return Err(Error::DataCutShort {
                    width,
                    height,
                    needed: bytes,
                    found: if packed { unpacked } else { stored },
                });
            }
            levels.push(StoredLevel {
                width,
                height,
                start,
                stored: if packed { stored } else { bytes },
                bytes,
            });
        }
        let top_first = top_first(container, &key_values(source, key_start.into(), key_length));
        Ok(Self {
            container,
            texels,
            srgb,
            width,
            height,
            packed,
            top_first,
            levels,
        })
    }

    fn ktx<R: Read + Seek>(source: &mut Source<R>) -> Result<Self, Error> {
        let container = Container::Ktx;
        let head = source
            .head
            .first_chunk::<{ KTX_HEADER as usize }>()
            .ok_or(Error::HeaderCutShort(container))?;
        let word = |at: usize| u32_at(head, at).unwrap_or(0);
        if word(12) != 0x0403_0201 {
            return Err(unsupported(container, "a file of the other byte order"));
        }
        let (width, height, count, key_length) = (word(36), word(40), word(56), word(60));
        check_shape(container, [width, height, word(44), word(48), word(52), count])?;
        let format = word(28);
        let (texels, srgb) = opengl_format(format).ok_or_else(|| {
            unsupported(
                container,
                format!("the OpenGL format {format:#x}, other than ETC2,"),
            )
        })?;
        let top_first = top_first(container, &key_values(source, KTX_HEADER, key_length));

        let mut start = KTX_HEADER + u64::from(key_length);
        let mut levels = Vec::new();
        for level in 0..count.max(1) {
            let (width, height) = (extent(width, level), extent(height, level));
            let bytes = texels.level_bytes(width, height);
            // the size of the level stands before it
            let end = start.saturating_add(4).saturating_add(bytes);
            let mut size = Vec::new();
            if end <= source.bytes {
                source.part(start..start + 4, &mut size)?;
            }
            let found = u64::from(u32_at(&size, 0).unwrap_or(0));
            if found != bytes {
                return Err(Error::DataCutShort {
                    width,
                    height,
                    needed: bytes,
                    found,
                });
            }
            levels.push(StoredLevel {
                width,
                height,
                start: start + 4,
                stored: bytes,
                bytes,
            });
            start = end.next_multiple_of(4);
        }
        Ok(Self {
            container,
            texels,
            srgb,
            width,
            height,
            packed: false,
            top_first,
            levels,
        })
    }
}

impl Plan {
    pub fn new<R: Read + Seek>(source: &mut Source<R>, options: &Options) -> Result<Self, Error> {
        let Header {
            container,
            texels,
            srgb,
            width,
            height,
            packed,
            top_first,
            mut levels,
        } = if source.head.starts_with(KTX) {
            Header::ktx(source)?
        } else {
            Header::ktx2(source)?
        };
        let mut warnings = Vec::new();
        let (declared, possible) = (levels.len() as u32, full_chain(width, height));
        if declared > possible {
            warnings.push(Warning::TooManyLevels { declared, possible });
            levels.truncate(possible as usize);
        }

        // levels too large are skipped; when all are, the smallest is scaled down
        let max_size = options.max_size.max(1);
        let too_large = levels
            .iter()
            .take_while(|level| level.width.max(level.height) > max_size)
            .count();
        let shrink = too_large == levels.len();
        levels.drain(..if shrink { too_large - 1 } else { too_large });
        let first = &levels[0];
        let (mut kept_width, mut kept_height) = (first.width, first.height);
        if shrink {
            warnings.push(Warning::ScaledDown {
                width: first.width,
                height: first.height,
            });
            while kept_width.max(kept_height) > max_size {
                (kept_width, kept_height) = (extent(kept_width, 1), extent(kept_height, 1));
            }
        }
        let format = match texels {
            Texels::Blocks(format) if !shrink => format,
            _ => PixelFormat::Rgba8,
        };
        if packed || format == PixelFormat::Rgba8 {
            check_size(first.width, first.height, options)?;
        }

        // a file which doesn't state it is taken as the dds files are
        let top_first = top_first.unwrap_or(options.dds_top_first);
        let mut upside_down = false;
        if let Texels::Blocks(format) = texels
            && top_first
            && !shrink
            && !flip::can_flip(format)
        {
            warnings.push(Warning::CannotFlip(format));
            upside_down = true;
        }
        let generated = format == PixelFormat::Rgba8 && levels.len() == 1 && options.generate_mips;
        let info = TextureInfo {
            container,
            format,
            width: kept_width,
            height: kept_height,
            stored_width: width,
            stored_height: height,
            levels: if generated {
                full_chain(kept_width, kept_height)
            } else {
                levels.len() as u32
            },
            shape: Shape::Flat,
            has_alpha: texels.has_alpha().unwrap_or(true),
            declared_srgb: srgb,
        };
        Ok(Self {
            info,
            warnings,
            texels,
            packed,
            levels,
            flip: top_first && !upside_down,
            upside_down,
            shrink,
        })
    }

    /// Looks whether the alpha of BC7 is used, on a level small enough to be read quickly.
    pub fn look_at_alpha<R: Read + Seek>(&mut self, source: &mut Source<R>) {
        let small = |level: &&StoredLevel| level.width.max(level.height) <= 256;
        if self.texels.has_alpha().is_none()
            && let Some(level) = self.levels.iter().find(small).or(self.levels.last())
        {
            let mut blocks = Vec::new();
            // a level which can't be read is taken for a translucent one, as in the original
            self.info.has_alpha = self.read(source, level, &mut blocks).is_err() || bc7_has_alpha(&blocks);
        }
    }

    /// Leaves only the smallest level whose longer side isn't below `side`.
    pub fn keep_only(&mut self, side: u32) {
        let index = self
            .levels
            .iter()
            .rposition(|level| level.width.max(level.height) >= side)
            .unwrap_or(0);
        self.levels.truncate(index + 1);
        self.levels.drain(..index);
        self.info.levels = 1;
        self.info.width = self.levels[0].width;
        self.info.height = self.levels[0].height;
    }

    /// Appends a level to `out`, unpacked.
    fn read<R: Read + Seek>(
        &self,
        source: &mut Source<R>,
        level: &StoredLevel,
        out: &mut Vec<u8>,
    ) -> Result<(), Error> {
        let stored = level.start..level.start + level.stored;
        if !self.packed {
            return source.part(stored, out);
        }
        let failed = |what: String| {
            let (width, height) = (level.width, level.height);
            broken(
                self.info.container,
                format!("the mip level of {width}x{height} can't be unpacked: {what}"),
            )
        };
        // no encoder makes anything much longer, so there is no need to read it
        if level.stored > level.bytes.saturating_mul(2).saturating_add(1024) {
            return Err(failed(format!(
                "{} bytes packed for {} unpacked",
                level.stored, level.bytes
            )));
        }
        let mut packed = Vec::with_capacity(level.stored as usize);
        source.part(stored, &mut packed)?;
        let mut decoder = FrameDecoder::new();
        decoder.set_max_window_size(level.bytes.max(USUAL_WINDOW));
        let start = out.len();
        out.resize(start + level.bytes as usize, 0);
        let unpacked = decoder
            .decode_all(&packed, &mut out[start..])
            .map_err(|error| failed(error.to_string()))?;
        if unpacked as u64 != level.bytes {
            return Err(failed(format!(
                "it gives {unpacked} bytes, expected {}",
                level.bytes
            )));
        }
        Ok(())
    }

    /// Reads the levels and makes the texture of them.
    pub fn build<R: Read + Seek>(self, source: &mut Source<R>, options: &Options) -> Result<Texture, Error> {
        let mut data = Vec::new();
        // of what the file holds itself, so there is no promise in it
        if !self.packed {
            data.reserve(self.levels.iter().map(|level| level.bytes as usize).sum());
        }
        let mut level_data = Vec::new();
        for level in &self.levels {
            let (mut width, mut height) = (level.width, level.height);
            if let Texels::Blocks(format) = self.texels
                && !self.shrink
            {
                let start = data.len();
                self.read(source, level, &mut data)?;
                if self.flip {
                    flip::flip_level(format, &mut data[start..], width, height);
                }
                continue;
            }
            level_data.clear();
            self.read(source, level, &mut level_data)?;
            let mut texels = match self.texels {
                Texels::Blocks(format) => decode::level(format, width, height, &level_data, options.color)?,
                Texels::Etc(kind) => decode::paint(width, height, &level_data, kind.block_bytes(), |block| {
                    etc2::decode(kind, block)
                }),
                Texels::Rgba => std::mem::take(&mut level_data),
                Texels::Bgra => {
                    let texels = level_data.as_chunks_mut::<4>().0;
                    texels.iter_mut().for_each(|texel| texel.swap(0, 2));
                    std::mem::take(&mut level_data)
                }
            };
            if self.flip {
                flip::flip_level(PixelFormat::Rgba8, &mut texels, width, height);
            }
            while self.shrink && (width, height) != (self.info.width, self.info.height) {
                texels = halve(&texels, width, height, options.color);
                (width, height) = (extent(width, 1), extent(height, 1));
            }
            data.append(&mut texels);
        }
        if self.levels.len() == 1 && self.info.levels > 1 {
            append_chain(&mut data, 0, self.info.width, self.info.height, options.color);
        }
        Ok(Texture::assemble(self.info, data))
    }
}
