// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/Texture.cpp (load_DDS, bc7_components)
//! Dds files. The original takes DXT1, DXT3, DXT5 and BC7 only; the other formats are read here too.

use std::ops::Range;

use crate::decode;
use crate::error::{Error, Warning};
use crate::flip;
use crate::format::{Container, PixelFormat, Shape};
use crate::load::{Options, check_size};
use crate::mip::{extent, full_chain, halve};
use crate::pixel::{Layout, Wide};
use crate::texture::{Texture, TextureInfo, append_chain};

/// The header with its extension.
pub(crate) const HEADER_BYTES: usize = 128 + 20;

/// How the texels are in the file.
#[derive(Clone, Debug, PartialEq)]
enum Source {
    Blocks(PixelFormat),
    Plain(Layout),
    Wide(Wide),
}

impl Source {
    fn level_bytes(&self, width: u32, height: u32) -> u64 {
        match self {
            Self::Blocks(format) => format.level_bytes(width, height),
            Self::Plain(layout) => layout.row_bytes(width).saturating_mul(height.into()),
            Self::Wide(wide) => (u64::from(width) * u64::from(height)).saturating_mul(wide.bytes() as u64),
        }
    }
}

struct StoredLevel {
    width: u32,
    height: u32,
    /// Where it is in its layer.
    bytes: Range<u64>,
}

/// What is to be read of a file and what it becomes, made of its header and its length.
pub(crate) struct Plan {
    /// `has_alpha` isn't certain while `alpha_probe` is there.
    pub info: TextureInfo,
    pub warnings: Vec<Warning>,
    /// Part of the file with BC7 blocks which show whether the alpha is used (see [`crate::alpha::bc7_has_alpha`]).
    pub alpha_probe: Option<Range<u64>>,
    source: Source,
    /// Where the first layer begins, and the bytes of each.
    start: u64,
    layer_bytes: u64,
    levels: Vec<StoredLevel>,
    flip: bool,
    /// The texture begins with the top row all the same: its blocks can't be turned over.
    pub upside_down: bool,
    /// All the levels are too large: the last one is to be scaled down.
    shrink: bool,
}

/// What the pixel format of the header (and its extension) says.
struct Description {
    source: Source,
    srgb: bool,
    /// Nothing when only the blocks can tell.
    has_alpha: Option<bool>,
}

fn broken(what: String) -> Error {
    Error::BadHeader {
        container: Container::Dds,
        what,
    }
}

fn unsupported(what: impl Into<String>) -> Error {
    Error::Unsupported {
        container: Container::Dds,
        what: what.into(),
    }
}

fn blocks(format: PixelFormat, srgb: bool) -> Description {
    let has_alpha = match format {
        PixelFormat::Bc2 | PixelFormat::Bc3 => Some(true),
        PixelFormat::Bc7 => None,
        _ => Some(false),
    };
    Description {
        source: Source::Blocks(format),
        srgb,
        has_alpha,
    }
}

fn plain(bits: u32, masks: [u32; 4], srgb: bool) -> Result<Description, Error> {
    let layout = Layout::new(bits, masks).map_err(broken)?;
    Ok(Description {
        has_alpha: Some(layout.has_alpha()),
        source: Source::Plain(layout),
        srgb,
    })
}

fn wide(wide: Wide) -> Description {
    Description {
        has_alpha: Some(wide.has_alpha()),
        source: Source::Wide(wide),
        srgb: false,
    }
}

/// The format of the extended header, a number of DXGI_FORMAT.
fn dxgi(format: u32) -> Result<Description, Error> {
    use PixelFormat::*;
    const RGB: [u32; 3] = [0xff, 0xff00, 0xff_0000];
    let with_alpha = |[r, g, b]: [u32; 3], alpha: u32| [r, g, b, alpha];
    let bgr = [RGB[2], RGB[1], RGB[0]];
    match format {
        2 => Ok(wide(Wide::Float(4))),
        6 => Ok(wide(Wide::Float(3))),
        10 => Ok(wide(Wide::Half(4))),
        11 => Ok(wide(Wide::Unsigned(4))),
        16 => Ok(wide(Wide::Float(2))),
        26 => Ok(wide(Wide::Packed)),
        34 => Ok(wide(Wide::Half(2))),
        35 => Ok(wide(Wide::Unsigned(2))),
        41 => Ok(wide(Wide::Float(1))),
        54 => Ok(wide(Wide::Half(1))),
        56 => Ok(wide(Wide::Unsigned(1))),
        67 => Ok(wide(Wide::SharedExponent)),
        70 | 71 => Ok(blocks(Bc1, false)),
        72 => Ok(blocks(Bc1, true)),
        73 | 74 => Ok(blocks(Bc2, false)),
        75 => Ok(blocks(Bc2, true)),
        76 | 77 => Ok(blocks(Bc3, false)),
        78 => Ok(blocks(Bc3, true)),
        79 | 80 => Ok(blocks(Bc4, false)),
        81 => Ok(blocks(Bc4Signed, false)),
        82 | 83 => Ok(blocks(Bc5, false)),
        84 => Ok(blocks(Bc5Signed, false)),
        94 | 95 => Ok(blocks(Bc6h, false)),
        96 => Ok(blocks(Bc6hSigned, false)),
        97 | 98 => Ok(blocks(Bc7, false)),
        99 => Ok(blocks(Bc7, true)),
        // R10G10B10A2
        23 | 24 => plain(32, [0x3ff, 0xf_fc00, 0x3ff0_0000, 0xc000_0000], false),
        // R8G8B8A8, B8G8R8A8, B8G8R8X8
        27..=29 => plain(32, with_alpha(RGB, 0xff00_0000), format == 29),
        87 | 90 | 91 => plain(32, with_alpha(bgr, 0xff00_0000), format == 91),
        88 | 92 | 93 => plain(32, with_alpha(bgr, 0), format == 93),
        // R8G8, R8, A8
        48 | 49 => plain(16, [0xff, 0xff00, 0, 0], false),
        60 | 61 => plain(8, [0xff, 0, 0, 0], false),
        65 => plain(8, [0, 0, 0, 0xff], false),
        // B5G6R5, B5G5R5A1, B4G4R4A4, A4B4G4R4
        85 => plain(16, [0xf800, 0x7e0, 0x1f, 0], false),
        86 => plain(16, [0x7c00, 0x3e0, 0x1f, 0x8000], false),
        115 => plain(16, [0xf00, 0xf0, 0xf, 0xf000], false),
        191 => plain(16, [0xf000, 0xf00, 0xf0, 0xf], false),
        other => Err(unsupported(format!("the DXGI format {other}"))),
    }
}

/// The format of a header without the extension.
fn legacy(word: impl Fn(usize) -> u32) -> Result<Description, Error> {
    use PixelFormat::*;
    const ALPHA_TEXELS: u32 = 0x1;
    const ALPHA_ONLY: u32 = 0x2;
    const CODE: u32 = 0x4;
    const RGB: u32 = 0x40;
    const LUMINANCE: u32 = 0x2_0000;

    let (flags, code) = (word(80), word(84).to_le_bytes());
    // the original looks at the code alone
    match &code {
        b"DXT1" => return Ok(blocks(Bc1, false)),
        // 2 and 4 are 3 and 5 with the colour multiplied by alpha
        b"DXT2" | b"DXT3" => return Ok(blocks(Bc2, false)),
        b"DXT4" | b"DXT5" => return Ok(blocks(Bc3, false)),
        b"ATI1" | b"BC4U" => return Ok(blocks(Bc4, false)),
        b"BC4S" => return Ok(blocks(Bc4Signed, false)),
        b"ATI2" | b"BC5U" => return Ok(blocks(Bc5, false)),
        b"BC5S" => return Ok(blocks(Bc5Signed, false)),
        _ => {}
    }
    if flags & CODE != 0 {
        // numbers of D3DFORMAT in place of letters
        match u32::from_le_bytes(code) {
            36 => return Ok(wide(Wide::Unsigned(4))),
            111 => return Ok(wide(Wide::Half(1))),
            112 => return Ok(wide(Wide::Half(2))),
            113 => return Ok(wide(Wide::Half(4))),
            114 => return Ok(wide(Wide::Float(1))),
            115 => return Ok(wide(Wide::Float(2))),
            116 => return Ok(wide(Wide::Float(4))),
            _ => {}
        }
        return Err(unsupported(format!("the format \"{}\"", code.escape_ascii())));
    }
    let (bits, [red, green, blue, alpha]) = (word(88), [92, 96, 100, 104].map(&word));
    let alpha = if flags & (ALPHA_TEXELS | ALPHA_ONLY) != 0 {
        alpha
    } else {
        0
    };
    if flags & RGB != 0 {
        plain(bits, [red, green, blue, alpha], false)
    } else if flags & LUMINANCE != 0 {
        plain(bits, [red, red, red, alpha], false)
    } else if flags & ALPHA_ONLY != 0 {
        plain(bits, [0, 0, 0, alpha], false)
    } else {
        Err(unsupported(format!("a pixel format with the flags {flags:#x}")))
    }
}

impl Plan {
    /// `head`: the first [`HEADER_BYTES`] of the file, or all of a shorter one.
    pub fn new(head: &[u8], file_bytes: u64, options: &Options) -> Result<Self, Error> {
        const CUBE: u32 = 0x200;
        const ALL_FACES: u32 = 0xfc00;
        const VOLUME: u32 = 0x20_0000;
        const ALPHA_UNKNOWN: u32 = 0;
        const ALPHA_OPAQUE: u32 = 3;

        let word = |at: usize| {
            head.get(at..at + 4).map_or(0, |bytes| {
                u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
            })
        };
        let extended = word(84).to_le_bytes() == *b"DX10";
        let start = if extended { 148 } else { 128 };
        if head.len() < start {
            return Err(Error::HeaderCutShort(Container::Dds));
        }
        let (height, width, depth, declared) = (word(12), word(16), word(24), word(28));
        if width == 0 || height == 0 {
            return Err(Error::Empty { width, height });
        }
        let (description, mut has_alpha, cube) = if extended {
            let (format, dimension, flags, array) = (word(128), word(132), word(136), word(140));
            if array > 1 {
                return Err(unsupported("an array of textures"));
            }
            if dimension == 4 {
                return Err(unsupported("a volume texture"));
            }
            let description = dxgi(format)?;
            let has_alpha = match word(144) & 7 {
                _ if description.has_alpha == Some(false) => Some(false),
                ALPHA_UNKNOWN => description.has_alpha,
                mode => Some(mode != ALPHA_OPAQUE),
            };
            (description, has_alpha, flags & 4 != 0)
        } else {
            let faces = word(112);
            if faces & VOLUME != 0 && depth > 1 {
                return Err(unsupported("a volume texture"));
            }
            if faces & CUBE != 0 && faces & ALL_FACES != ALL_FACES {
                return Err(unsupported("a cube map without all the faces"));
            }
            let description = legacy(word)?;
            let has_alpha = description.has_alpha;
            (description, has_alpha, faces & CUBE != 0)
        };
        let source = description.source;
        let shape = if cube { Shape::Cube } else { Shape::Flat };

        let mut warnings = Vec::new();
        let possible = full_chain(width, height);
        // a file without a chain may say 0
        let declared = declared.max(1);
        if declared > possible {
            warnings.push(Warning::TooManyLevels { declared, possible });
        }
        let declared = declared.min(possible);

        // the levels the file holds whole
        let found = file_bytes.saturating_sub(start as u64);
        let mut levels = Vec::new();
        let mut layer_bytes = 0u64;
        for level in 0..declared {
            let (width, height) = (extent(width, level), extent(height, level));
            let end = layer_bytes.saturating_add(source.level_bytes(width, height));
            if end > found && !cube {
                break;
            }
            levels.push(StoredLevel {
                width,
                height,
                bytes: layer_bytes..end,
            });
            layer_bytes = end;
        }
        // a cube map cut short lacks whole faces
        let needed = if cube {
            layer_bytes.saturating_mul(6)
        } else {
            source.level_bytes(width, height)
        };
        if needed > found {
            return Err(Error::DataCutShort {
                width,
                height,
                needed,
                found,
            });
        }
        let held = levels.len() as u32;
        if held < declared {
            warnings.push(Warning::LevelsMissing { declared, held });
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
        let format = match source {
            Source::Blocks(format) if !shrink => format,
            _ => PixelFormat::Rgba8,
        };
        if shrink {
            warnings.push(Warning::ScaledDown {
                width: first.width,
                height: first.height,
            });
            while kept_width.max(kept_height) > max_size {
                (kept_width, kept_height) = (extent(kept_width, 1), extent(kept_height, 1));
            }
        }
        if format == PixelFormat::Rgba8 {
            check_size(first.width, first.height, options)?;
        }
        let generated = format == PixelFormat::Rgba8 && levels.len() == 1 && options.generate_mips;

        let top_first = options.dds_top_first && !cube;
        let mut upside_down = false;
        if let Source::Blocks(format) = source
            && top_first
            && !shrink
            && !flip::can_flip(format)
        {
            warnings.push(Warning::CannotFlip(format));
            upside_down = true;
        }

        let mut alpha_probe = None;
        if has_alpha.is_none() {
            // small enough to be read quickly, while translucent areas a few texels wide still show in it
            let probe = levels
                .iter()
                .find(|level| level.width.max(level.height) <= 256)
                .or(levels.last());
            alpha_probe = probe.map(|level| start as u64 + level.bytes.start..start as u64 + level.bytes.end);
            has_alpha = Some(true);
        }
        let info = TextureInfo {
            container: Container::Dds,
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
            shape,
            has_alpha: has_alpha.unwrap_or(true),
            declared_srgb: description.srgb,
        };
        Ok(Self {
            info,
            warnings,
            alpha_probe,
            source,
            start: start as u64,
            layer_bytes,
            levels,
            flip: top_first && !upside_down,
            upside_down,
            shrink,
        })
    }

    /// The parts of the file with the texels which are needed, one for each layer.
    pub fn parts(&self) -> impl Iterator<Item = Range<u64>> + '_ {
        let kept = self.levels.first().map_or(0, |level| level.bytes.start)
            ..self.levels.last().map_or(0, |level| level.bytes.end);
        (0..u64::from(self.info.shape.layers())).map(move |layer| {
            let start = self.start + layer * self.layer_bytes;
            start + kept.start..start + kept.end
        })
    }

    /// Leaves only the smallest level whose longer side isn't below `side`, and only the first layer.
    pub fn keep_only(&mut self, side: u32) {
        let index = self
            .levels
            .iter()
            .rposition(|level| level.width.max(level.height) >= side)
            .unwrap_or(0);
        self.levels.truncate(index + 1);
        self.levels.drain(..index);
        self.info.shape = Shape::Flat;
        self.info.levels = 1;
        self.info.width = self.levels[0].width;
        self.info.height = self.levels[0].height;
    }

    /// Makes the texture of the parts [`Plan::parts`] asked for, put together.
    pub fn build(self, mut data: Vec<u8>, options: &Options) -> Result<Texture, Error> {
        let layers = self.info.shape.layers() as usize;
        let layer_bytes = data.len() / layers;
        let first = self.levels[0].bytes.start;
        let within =
            |level: &StoredLevel| (level.bytes.start - first) as usize..(level.bytes.end - first) as usize;
        // blocks to be decoded are turned over afterwards, which works with all of them
        if let (Source::Blocks(format), true, false) = (&self.source, self.flip, self.shrink) {
            for layer in data.chunks_exact_mut(layer_bytes) {
                for level in &self.levels {
                    flip::flip_level(*format, &mut layer[within(level)], level.width, level.height);
                }
            }
        }
        if !self.shrink && matches!(self.source, Source::Blocks(_)) {
            return Ok(Texture::assemble(self.info, data));
        }
        let mut texels = Vec::with_capacity(self.info.data_bytes() as usize);
        for layer in data.chunks_exact(layer_bytes) {
            let start = texels.len();
            for level in &self.levels {
                let (mut width, mut height) = (level.width, level.height);
                let stored = &layer[within(level)];
                let mut image = match &self.source {
                    Source::Blocks(format) => decode::level(*format, width, height, stored, options.color)?,
                    Source::Plain(layout) => {
                        let mut image = Vec::new();
                        layout.convert(stored, &mut image);
                        image
                    }
                    Source::Wide(wide) => wide.convert(stored, options.color),
                };
                if self.flip {
                    flip::flip_level(PixelFormat::Rgba8, &mut image, width, height);
                }
                if self.shrink {
                    while (width, height) != (self.info.width, self.info.height) {
                        image = halve(&image, width, height, options.color);
                        (width, height) = (extent(width, 1), extent(height, 1));
                    }
                }
                texels.extend_from_slice(&image);
            }
            if self.levels.len() == 1 && self.info.levels > 1 {
                append_chain(
                    &mut texels,
                    start,
                    self.info.width,
                    self.info.height,
                    options.color,
                );
            }
        }
        Ok(Texture::assemble(self.info, texels))
    }
}
