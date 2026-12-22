// SPDX-License-Identifier: MPL-2.0
//! Png and jpg files, decoded by the `image` crate.

use std::io::{BufRead, Seek};

use image::codecs::{jpeg::JpegDecoder, png::PngDecoder};
use image::{ColorType, DynamicImage, ImageDecoder, ImageError};

use crate::error::Error;
use crate::format::Container;
use crate::load::{Options, PlainInfo, check_held, check_size};
use crate::picture::{Image, flip_rows};

/// How many bytes one byte of a deflate stream can become at most.
const DEFLATE_RATIO: u64 = 1032;
/// How many texels a byte of a jpg file can stand for at most: a block of 64 takes a bit or more.
const JPEG_RATIO: u64 = 1024;

fn coded(container: Container) -> impl Fn(ImageError) -> Error {
    move |source| Error::Coded { container, source }
}

fn info_of(decoder: &impl ImageDecoder) -> PlainInfo {
    let (width, height) = decoder.dimensions();
    // Grey with alpha is taken as opaque: the original keeps the alpha only of four channels, and such pictures were made to
    // look right there.
    let has_alpha = matches!(decoder.color_type(), ColorType::Rgba8 | ColorType::Rgba16);
    PlainInfo {
        width,
        height,
        has_alpha,
    }
}

/// What the header says of the image.
pub(crate) fn describe(container: Container, reader: impl BufRead + Seek) -> Result<PlainInfo, Error> {
    match container {
        Container::Jpeg => JpegDecoder::new(reader).map(|decoder| info_of(&decoder)),
        _ => PngDecoder::new(reader).map(|decoder| info_of(&decoder)),
    }
    .map_err(coded(container))
}

/// Reads the texels, the bottom row first.
pub(crate) fn read(
    container: Container,
    file: &[u8],
    options: &Options,
) -> Result<(Image, PlainInfo), Error> {
    let reader = std::io::Cursor::new(file);
    match container {
        Container::Jpeg => decode(container, JpegDecoder::new(reader), file, options),
        _ => decode(container, PngDecoder::new(reader), file, options),
    }
}

fn decode<D: ImageDecoder>(
    container: Container,
    decoder: Result<D, ImageError>,
    file: &[u8],
    options: &Options,
) -> Result<(Image, PlainInfo), Error> {
    let decoder = decoder.map_err(coded(container))?;
    let info = info_of(&decoder);
    let (width, height) = (info.width, info.height);
    check_size(width, height, options)?;
    // a small file which claims to be a huge picture is turned down before any memory is taken for it
    let texels = u64::from(width) * u64::from(height);
    let (needed, held) = if container == Container::Jpeg {
        (texels, file.len() as u64 * JPEG_RATIO)
    } else {
        // from the IHDR chunk, always the first: the decoder tells only what it makes of a palette
        let field = |at: usize| u64::from(file.get(at).copied().unwrap_or(0));
        let channels = match field(25) {
            2 => 3,
            4 => 2,
            6 => 4,
            _ => 1,
        };
        let bits = field(24) * channels;
        (
            texels.saturating_mul(bits).div_ceil(8),
            file.len() as u64 * DEFLATE_RATIO,
        )
    };
    check_held(width, height, needed, held)?;
    let mut rgba = DynamicImage::from_decoder(decoder)
        .map_err(coded(container))?
        .into_rgba8()
        .into_raw();
    if !info.has_alpha {
        rgba.as_chunks_mut::<4>()
            .0
            .iter_mut()
            .for_each(|texel| texel[3] = 255);
    }
    flip_rows(&mut rgba, width as usize * 4);
    Ok((Image { width, height, rgba }, info))
}
