// SPDX-License-Identifier: MPL-2.0
use std::fs::File;
use std::io::{BufReader, Cursor, Read, Seek, SeekFrom};
use std::ops::Range;
use std::path::Path;

use crate::alpha::bc7_has_alpha;
use crate::error::{Error, FileError, Warning};
use crate::format::{ColorSpace, Container, PixelFormat, Shape};
use crate::mip::{extent, full_chain, halve};
use crate::name::Traits;
use crate::picture::{Image, flip_rows};
use crate::texture::{Texture, TextureInfo, append_chain};
use crate::{bmp, coded, dds, decode, khronos, tga};

/// The longest file read whole.
const MAX_FILE_BYTES: u64 = 1 << 30;

/// How textures are to be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    /// The longest side a texture may have (`maxtexturesize` of the original, 4096). Of a file with mip levels the larger
    /// ones are skipped, other images are scaled down.
    pub max_size: u32,
    /// The most texels an image which has to be decoded may have in its file; it bounds the memory taken for one.
    pub max_pixels: u64,
    /// `.dds` files begin with the top row and are to be turned over (`ddsupperorigin` of the original, off). It holds also
    /// for `.ktx2` and `.ktx` files which don't say themselves which way they are.
    pub dds_top_first: bool,
    /// What the texels mean to the material: colour is averaged in linear light.
    pub color: ColorSpace,
    /// Make the mip levels of images which are plain texels without any.
    pub generate_mips: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            max_size: 4096,
            max_pixels: 1 << 27,
            dds_top_first: false,
            color: ColorSpace::Srgb,
            generate_mips: true,
        }
    }
}

impl Options {
    /// The options for a texture with the given traits: a raw one is linear and never scaled down.
    pub fn with_traits(mut self, traits: Traits) -> Self {
        if traits.raw {
            self.max_size = u32::MAX;
            self.color = ColorSpace::Linear;
        }
        self
    }
}

/// A texture and what was found wrong with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loaded {
    pub texture: Texture,
    pub warnings: Vec<Warning>,
}

/// What the header of a file of plain texels says.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PlainInfo {
    pub width: u32,
    pub height: u32,
    pub has_alpha: bool,
}

/// Turns down images without texels or with too many.
pub(crate) fn check_size(width: u32, height: u32, options: &Options) -> Result<(), Error> {
    if width == 0 || height == 0 {
        return Err(Error::Empty { width, height });
    }
    let limit = options.max_pixels;
    if u64::from(width) * u64::from(height) > limit {
        return Err(Error::TooLarge { width, height, limit });
    }
    Ok(())
}

/// Turns down images of which less than a half is there, before memory is taken for them. The original shows what there
/// is of a file cut short.
pub(crate) fn check_held(width: u32, height: u32, needed: u64, found: u64) -> Result<(), Error> {
    if found < needed.div_ceil(2) {
        return Err(Error::DataCutShort {
            width,
            height,
            needed,
            found,
        });
    }
    Ok(())
}

/// Tells the kind of a file by its first bytes; `extension` matters only to the kinds without a signature.
fn container_of(head: &[u8], extension: Option<&str>) -> Result<Container, Error> {
    let is = |wanted: &str| {
        extension.is_some_and(|found| found.trim_start_matches('.').eq_ignore_ascii_case(wanted))
    };
    Ok(if head.starts_with(b"DDS ") {
        Container::Dds
    } else if head.starts_with(khronos::KTX2) {
        Container::Ktx2
    } else if head.starts_with(khronos::KTX) {
        Container::Ktx
    } else if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        Container::Png
    } else if head.starts_with(&[0xff, 0xd8, 0xff]) {
        Container::Jpeg
    } else if head.starts_with(b"BM") {
        Container::Bmp
    } else if is("tex") && (head.starts_with(b"RGB ") || head.starts_with(b"RGBA")) {
        Container::Tex
    } else if is("tga")
        || (!["dds", "ktx2", "ktx", "tex"].into_iter().any(is) && tga::Header::parse(head).is_ok())
    {
        Container::Tga
    } else {
        return Err(Error::NotRecognised(head[..head.len().min(8)].to_vec()));
    })
}

/// The size of a tex file: after four letters.
fn tex_info(head: &[u8]) -> Result<PlainInfo, Error> {
    let number = |at: usize| {
        let bytes = head.get(at..).and_then(|rest| rest.first_chunk::<4>());
        bytes
            .map(|bytes| u32::from_le_bytes(*bytes))
            .ok_or(Error::HeaderCutShort(Container::Tex))
    };
    Ok(PlainInfo {
        width: number(4)?,
        height: number(8)?,
        has_alpha: head[3] == b'A',
    })
}

fn read_tex(file: &[u8], warnings: &mut Vec<Warning>) -> Result<Image, Error> {
    let PlainInfo {
        width,
        height,
        has_alpha,
    } = tex_info(file)?;
    let data = &file[12..];
    let count = u64::from(width) * u64::from(height);
    let size = if has_alpha { 4 } else { 3 };
    let (needed, found) = (count.saturating_mul(size as u64), data.len() as u64);
    check_held(width, height, needed, found)?;
    if found < needed {
        warnings.push(Warning::TexelsMissing { needed, found });
    }
    let texels = data.chunks_exact(size).take(count as usize);
    let mut rgba = Vec::with_capacity(count as usize * 4);
    for texel in texels {
        rgba.extend([
            texel[0],
            texel[1],
            texel[2],
            if has_alpha { texel[3] } else { 255 },
        ]);
    }
    rgba.resize(count as usize * 4, 0);
    Ok(Image { width, height, rgba })
}

/// What a texture of plain texels becomes with the options.
fn plain_info(container: Container, plain: PlainInfo, options: &Options) -> TextureInfo {
    let PlainInfo {
        width: stored_width,
        height: stored_height,
        has_alpha,
    } = plain;
    let (mut width, mut height) = (stored_width, stored_height);
    while width.max(height) > options.max_size.max(1) {
        (width, height) = (extent(width, 1), extent(height, 1));
    }
    TextureInfo {
        container,
        format: PixelFormat::Rgba8,
        width,
        height,
        stored_width,
        stored_height,
        levels: if options.generate_mips {
            full_chain(width, height)
        } else {
            1
        },
        shape: Shape::Flat,
        has_alpha,
        declared_srgb: false,
    }
}

/// A file open for reading, with its length and its first bytes.
pub(crate) struct Source<R> {
    reader: R,
    pub bytes: u64,
    pub head: Vec<u8>,
}

/// What is to be read of a file which holds its texels the way graphics cards take them.
enum Plan {
    Dds(dds::Plan),
    Khronos(khronos::Plan),
}

impl Plan {
    fn info(&self) -> &TextureInfo {
        match self {
            Self::Dds(plan) => &plan.info,
            Self::Khronos(plan) => &plan.info,
        }
    }

    fn take_warnings(&mut self) -> Vec<Warning> {
        std::mem::take(match self {
            Self::Dds(plan) => &mut plan.warnings,
            Self::Khronos(plan) => &mut plan.warnings,
        })
    }

    fn keep_only(&mut self, side: u32) {
        match self {
            Self::Dds(plan) => plan.keep_only(side),
            Self::Khronos(plan) => plan.keep_only(side),
        }
    }

    /// Whether the texture will begin with the top row, against the rule.
    fn is_upside_down(&self) -> bool {
        match self {
            Self::Dds(plan) => plan.upside_down,
            Self::Khronos(plan) => plan.upside_down,
        }
    }
}

impl<R: Read + Seek> Source<R> {
    fn open(mut reader: R) -> Result<Self, Error> {
        let bytes = reader.seek(SeekFrom::End(0))?;
        reader.rewind()?;
        let mut head = Vec::with_capacity(dds::HEADER_BYTES);
        reader
            .by_ref()
            .take(dds::HEADER_BYTES as u64)
            .read_to_end(&mut head)?;
        Ok(Self { reader, bytes, head })
    }

    /// Appends a part of the file, which has been checked to be within it.
    pub fn part(&mut self, part: Range<u64>, out: &mut Vec<u8>) -> Result<(), Error> {
        self.reader.seek(SeekFrom::Start(part.start))?;
        let wanted = part.end - part.start;
        let read = self.reader.by_ref().take(wanted).read_to_end(out)?;
        if (read as u64) < wanted {
            return Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof).into());
        }
        Ok(())
    }

    fn whole(&mut self) -> Result<Vec<u8>, Error> {
        if self.bytes > MAX_FILE_BYTES {
            return Err(std::io::Error::from(std::io::ErrorKind::FileTooLarge).into());
        }
        let mut file = Vec::with_capacity(self.bytes as usize);
        self.part(0..self.bytes, &mut file)?;
        Ok(file)
    }

    /// What is to be read of the file; nothing for a kind which is read whole. With `alpha` the blocks of BC7 are looked at,
    /// whether they use it.
    fn plan(&mut self, container: Container, options: &Options, alpha: bool) -> Result<Option<Plan>, Error> {
        Ok(Some(match container {
            Container::Dds => {
                let mut plan = dds::Plan::new(&self.head, self.bytes, options)?;
                if let Some(probe) = plan.alpha_probe.take().filter(|_| alpha) {
                    let mut blocks = Vec::with_capacity((probe.end - probe.start) as usize);
                    self.part(probe, &mut blocks)?;
                    plan.info.has_alpha = bc7_has_alpha(&blocks);
                }
                Plan::Dds(plan)
            }
            Container::Ktx | Container::Ktx2 => {
                let mut plan = khronos::Plan::new(self, options)?;
                if alpha {
                    plan.look_at_alpha(self);
                }
                Plan::Khronos(plan)
            }
            _ => return Ok(None),
        }))
    }

    fn texture_of(&mut self, plan: Plan, options: &Options) -> Result<Texture, Error> {
        let plan = match plan {
            Plan::Dds(plan) => plan,
            Plan::Khronos(plan) => return plan.build(self, options),
        };
        let parts: Vec<_> = plan.parts().collect();
        let mut data = Vec::with_capacity(parts.iter().map(|part| (part.end - part.start) as usize).sum());
        for part in parts {
            self.part(part, &mut data)?;
        }
        plan.build(data, options)
    }

    /// Reads an image of plain texels, the bottom row first.
    fn image(
        &mut self,
        container: Container,
        options: &Options,
        warnings: &mut Vec<Warning>,
    ) -> Result<(Image, PlainInfo), Error> {
        if matches!(container, Container::Png | Container::Jpeg) {
            return coded::read(container, &self.whole()?, options);
        }
        let info = self.plain(container)?;
        check_size(info.width, info.height, options)?;
        let file = self.whole()?;
        let image = match container {
            Container::Tga => tga::read(&file, warnings),
            Container::Bmp => bmp::read(&file, warnings),
            _ => read_tex(&file, warnings),
        }?;
        Ok((image, info))
    }

    /// What the header says of an image of plain texels.
    fn plain(&mut self, container: Container) -> Result<PlainInfo, Error> {
        match container {
            Container::Tga => tga::Header::parse(&self.head).map(|header| header.info()),
            Container::Bmp => bmp::Header::parse(&self.head).map(|header| header.info()),
            Container::Tex => tex_info(&self.head),
            _ => {
                if self.bytes > MAX_FILE_BYTES {
                    return Err(std::io::Error::from(std::io::ErrorKind::FileTooLarge).into());
                }
                self.reader.rewind()?;
                coded::describe(container, BufReader::new(&mut self.reader))
            }
        }
    }
}

// the headers read at the start hold those of every kind
const _: () = assert!(bmp::HEADER_BYTES <= dds::HEADER_BYTES && tga::HEADER_BYTES <= dds::HEADER_BYTES);

/// Tells what a texture is from its headers, without its texels; what [`load_from`] gives then has the same description.
///
/// `extension` is that of the file's name. The kind of a file is told by its content; the name matters only where there
/// is no signature (tga, tex).
pub fn describe_from(
    reader: impl Read + Seek,
    extension: Option<&str>,
    options: &Options,
) -> Result<TextureInfo, Error> {
    let mut source = Source::open(reader)?;
    let container = container_of(&source.head, extension)?;
    if let Some(plan) = source.plan(container, options, true)? {
        return Ok(*plan.info());
    }
    let plain = source.plain(container)?;
    check_size(plain.width, plain.height, options)?;
    Ok(plain_info(container, plain, options))
}

/// [`describe_from`] for a file already in memory.
pub fn describe(file: &[u8], extension: Option<&str>, options: &Options) -> Result<TextureInfo, Error> {
    describe_from(Cursor::new(file), extension, options)
}

/// [`describe_from`] for a file on the disk.
pub fn describe_file(path: &Path, options: &Options) -> Result<TextureInfo, FileError> {
    with_file(path, |file, extension| describe_from(file, extension, options))
}

/// Reads a texture. Of a dds or ktx2 file only the levels which are kept are read.
pub fn load_from(
    reader: impl Read + Seek,
    extension: Option<&str>,
    options: &Options,
) -> Result<Loaded, Error> {
    let mut source = Source::open(reader)?;
    let container = container_of(&source.head, extension)?;
    if let Some(mut plan) = source.plan(container, options, true)? {
        let warnings = plan.take_warnings();
        return Ok(Loaded {
            texture: source.texture_of(plan, options)?,
            warnings,
        });
    }
    let mut warnings = Vec::new();
    let (image, plain) = source.image(container, options, &mut warnings)?;
    let info = plain_info(container, plain, options);
    let Image {
        mut width,
        mut height,
        rgba: mut data,
    } = image;
    if (width, height) != (info.width, info.height) {
        warnings.push(Warning::ScaledDown { width, height });
    }
    while (width, height) != (info.width, info.height) {
        data = halve(&data, width, height, options.color);
        (width, height) = (extent(width, 1), extent(height, 1));
    }
    if options.generate_mips {
        append_chain(&mut data, 0, width, height, options.color);
    }
    Ok(Loaded {
        texture: Texture::assemble(info, data),
        warnings,
    })
}

/// [`load_from`] for a file already in memory.
pub fn load(file: &[u8], extension: Option<&str>, options: &Options) -> Result<Loaded, Error> {
    load_from(Cursor::new(file), extension, options)
}

/// [`load_from`] for a file on the disk.
pub fn load_file(path: &Path, options: &Options) -> Result<Loaded, FileError> {
    with_file(path, |file, extension| load_from(file, extension, options))
}

/// Makes a small picture for people, its top row first, which fits a square of `max_side`. Images smaller than that keep
/// their size. Of a dds or ktx2 file only one level is read; of a cube map the first face is shown. Of a picture brighter
/// than white (BC6H) the brightness is drawn in, so that its brightest place becomes white.
///
/// Of the options [`Options::dds_top_first`] and [`Options::max_pixels`] matter.
pub fn thumbnail_from(
    reader: impl Read + Seek,
    extension: Option<&str>,
    max_side: u32,
    options: &Options,
) -> Result<Image, Error> {
    let options = Options {
        max_size: u32::MAX,
        generate_mips: false,
        ..options.clone()
    };
    let mut source = Source::open(reader)?;
    let container = container_of(&source.head, extension)?;
    let Some(mut plan) = source.plan(container, &options, false)? else {
        return Ok(source
            .image(container, &options, &mut Vec::new())?
            .0
            .fitted(max_side)
            .flipped());
    };
    let cube = plan.info().shape == Shape::Cube;
    plan.keep_only(max_side);
    let upright = cube || plan.is_upside_down();
    check_size(plan.info().width, plan.info().height, &options)?;
    let texture = source.texture_of(plan, &options)?;
    let TextureInfo {
        format,
        width,
        height,
        ..
    } = *texture.info();
    let mut rgba = decode::tone_mapped(format, width, height, texture.data())?;
    if !upright {
        flip_rows(&mut rgba, width as usize * 4);
    }
    Ok(Image { width, height, rgba }.fitted(max_side))
}

/// [`thumbnail_from`] for a file already in memory.
pub fn thumbnail(
    file: &[u8],
    extension: Option<&str>,
    max_side: u32,
    options: &Options,
) -> Result<Image, Error> {
    thumbnail_from(Cursor::new(file), extension, max_side, options)
}

/// [`thumbnail_from`] for a file on the disk.
pub fn thumbnail_file(path: &Path, max_side: u32, options: &Options) -> Result<Image, FileError> {
    with_file(path, |file, extension| {
        thumbnail_from(file, extension, max_side, options)
    })
}

fn with_file<T>(
    path: &Path,
    work: impl FnOnce(File, Option<&str>) -> Result<T, Error>,
) -> Result<T, FileError> {
    let extension = path.extension().and_then(|extension| extension.to_str());
    File::open(path)
        .map_err(Error::from)
        .and_then(|file| work(file, extension))
        .map_err(|source| FileError {
            path: path.to_owned(),
            source,
        })
}
