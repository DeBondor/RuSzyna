// SPDX-License-Identifier: MPL-2.0
// The decoders are ported from meshoptimizer (https://github.com/zeux/meshoptimizer): src/vertexcodec.cpp, src/indexcodec.cpp.
// Copyright (c) 2016-2026 Arseny Kapoulkine, under the MIT License:
//
// Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
// documentation files (the "Software"), to deal in the Software without restriction, including without limitation the
// rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit
// persons to whom the Software is furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all copies or substantial portions of the
// Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE
// WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
// COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
// OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
//! What packs the streams of a file: zstd, and the codecs of meshoptimizer for vertices and for a sequence of indices.
//!
//! Every function takes the size the result has to have and refuses what doesn't give it. Memory for the result is taken
//! as it comes, so a file can't ask for much more than it is worth.

use std::io::Read;

/// Up to this size whatever is packed is unpacked. A larger thing may not be more than [`MAX_RATIO`] times its size in the
/// file: vertices never are, and a few bytes which claim to be a gigabyte always are.
const SMALL: usize = 1 << 26;
const MAX_RATIO: usize = 2000;

/// Unpacks a frame of zstd whose head says how much is in it: at most `limit` bytes. `None` if it is broken.
pub(super) fn unzstd(packed: &[u8], limit: usize) -> Option<Vec<u8>> {
    let size = usize::try_from(content_size(packed)?).ok()?;
    if size > limit || (size > SMALL && size / MAX_RATIO > packed.len()) {
        return None;
    }
    let mut source = packed;
    let mut decoder = ruzstd::decoding::StreamingDecoder::new(&mut source).ok()?;
    let mut unpacked = Vec::with_capacity(size.min(SMALL));
    // one byte more than there may be, so that a frame which has more is found out
    let read = decoder.by_ref().take(size as u64 + 1).read_to_end(&mut unpacked);
    let decoder = decoder.into_frame_decoder();
    let whole = read.is_ok() && unpacked.len() == size && decoder.is_finished();
    let sum = decoder.get_checksum_from_data();
    let whole = whole && source.is_empty();
    (whole && (sum.is_none() || sum == decoder.get_calculated_checksum())).then_some(unpacked)
}

/// How many bytes the head of a frame says there are.
fn content_size(frame: &[u8]) -> Option<u64> {
    let head = frame.strip_prefix(&[0x28, 0xB5, 0x2F, 0xFD])?;
    let (&descriptor, rest) = head.split_first()?;
    let single = descriptor & 0x20 != 0;
    let dictionary = [0, 1, 2, 4][usize::from(descriptor & 3)];
    let size = rest.get(usize::from(!single) + dictionary..)?;
    match descriptor >> 6 {
        0 if single => size.first().map(|&size| size.into()),
        0 => None,
        1 => size
            .first_chunk()
            .map(|size| u64::from(u16::from_le_bytes(*size)) + 256),
        2 => size.first_chunk().map(|size| u32::from_le_bytes(*size).into()),
        _ => size.first_chunk().map(|size| u64::from_le_bytes(*size)),
    }
}

/// The most bytes so many vertices take in the codec, which caps what is worth unpacking before it.
pub(super) fn vertex_bound(count: usize, size: usize) -> usize {
    let block = block_size(size);
    let blocks = count.div_ceil(block);
    let head = (block / GROUP).div_ceil(4);
    let one = size / 4 + size * (head + block);
    blocks
        .saturating_mul(one)
        .saturating_add(1 + tail_size(size, 0).max(tail_size(size, 1)))
}

/// The same for indices, whatever they are.
pub(super) fn index_bound(count: usize, size: usize) -> usize {
    let bytes = (size * 8 + 2).div_ceil(7);
    count.saturating_mul(bytes).saturating_add(5)
}

/// The bytes of a stream are cut into groups of this many.
const GROUP: usize = 16;
/// Fewer bytes than that after the head of a run of groups are never right.
const GROUP_LIMIT: usize = 24;
const MAX_BLOCK: usize = 256;

fn block_size(vertex: usize) -> usize {
    (8192 / vertex / GROUP * GROUP).min(MAX_BLOCK)
}

/// The first vertex and what is known of the channels are at the end, padded.
fn tail_size(vertex: usize, version: u8) -> usize {
    match version {
        0 => vertex.max(32),
        _ => (vertex + vertex / 4).max(24),
    }
}

/// Vertices of `size` bytes, a multiple of 4 up to 256. `None` if the bytes don't give so many of them, neither more nor
/// fewer.
pub(super) fn vertices(packed: &[u8], count: usize, size: usize) -> Option<Vec<u8>> {
    debug_assert!(size.is_multiple_of(4) && (4..=256).contains(&size));
    let (&head, data) = packed.split_first()?;
    let version = head & 0x0F;
    if head & 0xF0 != 0xA0 || version > 1 {
        return None;
    }
    let padded = tail_size(size, version);
    let channels_size = if version == 0 { 0 } else { size / 4 };
    let tail = data.get(data.len().checked_sub(padded)?..)?;
    let tail = &tail[padded - size - channels_size..];
    let mut last = [0; 256];
    last[..size].copy_from_slice(&tail[..size]);
    let channels = &tail[size..];
    let block = block_size(size);
    // a block takes at least the head of each of its bytes, or a control byte for four of them
    let least = if version == 0 { size } else { size / 4 };
    if count.div_ceil(block).saturating_mul(least) > data.len() {
        return None;
    }
    let mut output = vec![0; count * size];
    let mut data = data;
    for vertices in output.chunks_mut(block * size) {
        data = vertex_block(data, vertices, size, &mut last, channels, version)?;
    }
    (data.len() == padded).then_some(output)
}

fn vertex_block<'d>(
    mut data: &'d [u8],
    output: &mut [u8],
    size: usize,
    last: &mut [u8; 256],
    channels: &[u8],
    version: u8,
) -> Option<&'d [u8]> {
    let count = output.len() / size;
    let aligned = count.next_multiple_of(GROUP);
    let mut control: &[u8] = &[];
    if version != 0 {
        (control, data) = data.split_at_checked(size / 4)?;
    }
    // one byte of all vertices after another: four of them make a channel
    let mut planes = [[0_u8; MAX_BLOCK]; 4];
    for channel in 0..size / 4 {
        let modes = control.get(channel).copied().unwrap_or(0);
        for (at, plane) in planes.iter_mut().enumerate() {
            match (version, modes >> (at * 2) & 3) {
                (0, _) => data = byte_groups(data, &mut plane[..aligned], [0, 2, 4, 8])?,
                (_, 0) => data = byte_groups(data, &mut plane[..aligned], [0, 1, 2, 4])?,
                (_, 1) => data = byte_groups(data, &mut plane[..aligned], [1, 2, 4, 8])?,
                (_, 2) => plane[..count].fill(0),
                _ => {
                    let (bytes, rest) = data.split_at_checked(count)?;
                    plane[..count].copy_from_slice(bytes);
                    data = rest;
                }
            }
        }
        let mode = channels.get(channel).copied().unwrap_or(0);
        let first = channel * 4;
        let mut previous = [last[first], last[first + 1], last[first + 2], last[first + 3]];
        for (at, vertex) in output.chunks_exact_mut(size).enumerate() {
            let delta = [planes[0][at], planes[1][at], planes[2][at], planes[3][at]];
            previous = match mode & 3 {
                0 => std::array::from_fn(|i| unzigzag8(delta[i]).wrapping_add(previous[i])),
                1 => {
                    let half = |i: usize| {
                        let delta = u16::from_le_bytes([delta[i], delta[i + 1]]);
                        let previous = u16::from_le_bytes([previous[i], previous[i + 1]]);
                        let delta = (delta & 1).wrapping_neg() ^ (delta >> 1);
                        delta.wrapping_add(previous).to_le_bytes()
                    };
                    let (low, high) = (half(0), half(2));
                    [low[0], low[1], high[0], high[1]]
                }
                2 => {
                    let turned = u32::from_le_bytes(delta).rotate_right(u32::from(mode >> 4));
                    (turned ^ u32::from_le_bytes(previous)).to_le_bytes()
                }
                _ => return None,
            };
            vertex[first..first + 4].copy_from_slice(&previous);
        }
        last[first..first + 4].copy_from_slice(&previous);
    }
    Some(data)
}

fn unzigzag8(value: u8) -> u8 {
    (value & 1).wrapping_neg() ^ (value >> 1)
}

/// Groups of 16 bytes, each kept in as few bits for a byte as do, by the two bits it has in the head.
fn byte_groups<'d>(data: &'d [u8], output: &mut [u8], bits: [u8; 4]) -> Option<&'d [u8]> {
    let (head, mut data) = data.split_at_checked((output.len() / GROUP).div_ceil(4))?;
    let (groups, _) = output.as_chunks_mut::<GROUP>();
    for (at, group) in groups.iter_mut().enumerate() {
        if data.len() < GROUP_LIMIT {
            return None;
        }
        let bits = bits[usize::from(head[at / 4] >> (at % 4 * 2) & 3)];
        data = match bits {
            0 => {
                group.fill(0);
                data
            }
            8 => {
                let (bytes, rest) = data.split_at(GROUP);
                group.copy_from_slice(bytes);
                rest
            }
            _ => {
                let (packed, mut large) = data.split_at(GROUP * usize::from(bits) / 8);
                let mask = (1_u8 << bits) - 1;
                let in_byte = 8 / usize::from(bits);
                for (at, value) in group.iter_mut().enumerate() {
                    // the bits of a byte go from the high ones down, but one by one they go up
                    let place = at % in_byte;
                    let place = if bits == 1 { place } else { in_byte - 1 - place };
                    *value = packed[at / in_byte] >> (place * usize::from(bits)) & mask;
                    if *value == mask {
                        // too large for so few bits: whole after the group
                        let (&whole, rest) = large.split_first()?;
                        *value = whole;
                        large = rest;
                    }
                }
                large
            }
        };
    }
    Some(data)
}

/// Indices. `None` if the bytes don't give so many of them, neither more nor fewer.
pub(super) fn indices(packed: &[u8], count: usize) -> Option<Vec<u32>> {
    let (&head, data) = packed.split_first()?;
    // an index takes a byte at least
    if head & 0xF0 != 0xD0 || head & 0x0F > 1 || data.len() < count.checked_add(4)? {
        return None;
    }
    let end = data.len() - 4;
    let mut last = [0_u32; 2];
    let mut at = 0;
    let mut output = Vec::with_capacity(count);
    for _ in 0..count {
        if at >= end {
            return None;
        }
        // up to five bytes of seven bits; the four bytes at the end let the last index be read without looking
        let mut value = 0_u32;
        for group in 0..5 {
            let byte = *data.get(at)?;
            at += 1;
            value |= u32::from(byte & 127) << (group * 7);
            if byte < 128 {
                break;
            }
        }
        let from = &mut last[(value & 1) as usize];
        let value = value >> 1;
        *from = from.wrapping_add((value & 1).wrapping_neg() ^ (value >> 1));
        output.push(*from);
    }
    (at == end).then_some(output)
}
