// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/eu07m/eu07m_io.cpp, model/eu07m/eu07m_store.cpp, model/eu07m/eu07m_build.cpp
// The encoders follow the format of meshoptimizer (https://github.com/zeux/meshoptimizer), Copyright (c) 2016-2026 Arseny Kapoulkine, MIT License.
//! Writes files for the tests; no such file comes with the game yet. Nothing here cares for size or speed, only for the
//! reader to meet every way of packing there is.

use bytemuck::Pod;
use rsz_core::glam::{Mat3, Quat, Vec3};
use rsz_model::eu07m::*;

#[derive(Clone, Copy, Debug, Default)]
pub struct Packing {
    pub zstd: bool,
    pub meshopt: bool,
    /// Of the codec for vertices.
    pub version: u8,
}

struct Section {
    id: FourCc,
    flags: u32,
    data: Vec<u8>,
    /// The size of an element, if it is a stream.
    element: Option<usize>,
}

pub fn write(contents: &Contents, packing: Packing) -> Vec<u8> {
    let mut contents = contents.clone();
    cut_referenced(&mut contents);
    let mut sections = Vec::new();
    let mut text: Vec<u8> = Vec::new();
    let mut ends = vec![0_u32];
    for string in &contents.strings {
        text.extend(string.as_bytes());
        ends.push(text.len() as u32);
    }
    let mut strings = [contents.strings.len() as u32, text.len() as u32].concat_bytes();
    strings.extend(bytemuck::cast_slice::<u32, u8>(&ends));
    strings.extend(text);
    let mut add = |id, data: Vec<u8>, element, required| {
        sections.push(Section {
            id,
            flags: if required { section_flag::REQUIRED } else { 0 },
            data,
            element,
        });
    };
    add(section::STRINGS, strings, None, true);
    fn table<T: Pod>(records: &[T]) -> Vec<u8> {
        let mut data = [records.len() as u32, size_of::<T>() as u32].concat_bytes();
        data.extend(bytemuck::cast_slice::<T, u8>(records));
        data
    }
    macro_rules! put {
        ($($id:ident $field:ident $how:ident $($required:literal)?;)*) => {$(
            let required = false $(|| $required)?;
            if required || !contents.$field.is_empty() {
                put!($how $id contents.$field, required);
            }
        )*};
        (table $id:ident $field:expr, $required:expr) => { add(section::$id, table(&$field), None, $required) };
        (plain $id:ident $field:expr, $required:expr) => { add(section::$id, bytemuck::cast_slice(&$field).to_vec(), None, $required) };
        (stream $id:ident $field:expr, $required:expr) => {{
            let element = size_of_val(&$field[..]) / $field.len().max(1);
            add(section::$id, bytemuck::cast_slice(&$field).to_vec(), Some(element), $required)
        }};
    }
    put! {
        NAME_INDEX name_index table;
        NODES nodes table true;
        TRANSFORMS matrices table;
        MESHES meshes table true;
        PRIMITIVES primitives table true;
        MATERIALS materials table true;
        SKINS skins table;
        JOINTS joints table;
        VERTEX_GROUPS vertex_groups table;
        GROUP_ITEMS group_items plain;
        GROUP_WEIGHTS group_weights plain;
        COMPONENTS components table;
        COMPONENT_DATA component_data plain;
        BOUNDS bounds table;
        EDIT edit table;
        CLIPS clips table;
        TRACKS tracks table;
        KEY_TIMES key_times plain;
        KEY_VECTORS key_vectors plain;
        KEY_ROTATIONS key_rotations plain;
        POSITIONS positions stream true;
        ATTRIBUTES attributes stream true;
        WEIGHTS weights stream;
        WIDE_WEIGHTS wide_weights stream;
        USER_DATA user_data stream;
        INDICES16 indices16 stream;
        INDICES32 indices32 stream;
    }
    if !contents.references.is_empty() {
        add(section::REFERENCES, table(&contents.references), None, true);
    }
    if !contents.bindings.is_empty() {
        add(
            section::BINDINGS,
            bytemuck::cast_slice(&contents.bindings).to_vec(),
            Some(4),
            true,
        );
    }
    for unknown in &contents.unknown {
        add(unknown.id, unknown.data.clone(), None, false);
    }
    finish(&contents, &sections, packing)
}

trait ConcatBytes {
    fn concat_bytes(&self) -> Vec<u8>;
}

impl ConcatBytes for [u32; 2] {
    fn concat_bytes(&self) -> Vec<u8> {
        bytemuck::bytes_of(self).to_vec()
    }
}

fn finish(contents: &Contents, sections: &[Section], packing: Packing) -> Vec<u8> {
    let list = size_of::<Header>();
    let mut file = vec![0; list + sections.len() * size_of::<SectionEntry>()];
    for (at, section) in sections.iter().enumerate() {
        file.resize(
            file.len()
                .next_multiple_of(if section.element.is_some() { 64 } else { 16 }),
            0,
        );
        let mut entry = SectionEntry {
            id: section.id,
            flags: section.flags,
            offset: file.len() as u64,
            stored_size: 0,
            size: section.data.len() as u64,
        };
        let mut data = section.data.clone();
        if let Some(element) = section.element.filter(|_| packing.meshopt && !data.is_empty()) {
            data = match section.id {
                section::INDICES16 => {
                    encode_indices(bytemuck::cast_slice(&data).iter().map(|i: &u16| u32::from(*i)))
                }
                section::INDICES32 => encode_indices(bytemuck::cast_slice(&data).iter().copied()),
                _ => encode_vertices(&data, element, packing.version),
            };
            entry.flags |= section_flag::MESHOPT;
        }
        if packing.zstd && !data.is_empty() {
            data = zstd(&data);
            entry.flags |= section_flag::ZSTD;
        }
        entry.stored_size = data.len() as u64;
        file.extend(data);
        let place = list + at * size_of::<SectionEntry>();
        file[place..place + size_of::<SectionEntry>()].copy_from_slice(bytemuck::bytes_of(&entry));
    }
    let header = Header {
        magic: MAGIC,
        major: MAJOR,
        minor: 0,
        flags: contents.flags,
        section_count: sections.len() as u32,
        list_offset: list as u64,
        file_size: file.len() as u64,
        content_hash: hash(&file[list..]),
        source_hash: contents.source_hash,
        reserved: [0; 16],
    };
    file[..list].copy_from_slice(bytemuck::bytes_of(&header));
    file
}

/// A frame of zstd whose head says how much is in it.
pub fn zstd(data: &[u8]) -> Vec<u8> {
    use ruzstd::encoding::{CompressionLevel, compress_to_vec};
    let mut frame = compress_to_vec(data, CompressionLevel::Fastest);
    // the head is the magic, a byte which says what is in it, and one with the size of the window
    assert_eq!(frame[4] & 0xE3, 0, "no size, no dictionary, a window");
    frame[4] |= 0xC0;
    frame.splice(6..6, (data.len() as u64).to_le_bytes());
    frame
}

/// Goes through all the ways a group and a channel can be kept, whichever of them fits.
pub fn encode_vertices(data: &[u8], size: usize, version: u8) -> Vec<u8> {
    let count = data.len() / size;
    let block = (8192 / size / 16 * 16).min(256);
    let mut out = vec![0xA0 | version];
    let modes: Vec<u8> = (0..size / 4)
        .map(|channel| {
            if version == 0 {
                0
            } else {
                [0, 1, 2 | 5 << 4][channel % 3]
            }
        })
        .collect();
    let mut last = data[..size].to_vec();
    for (number, vertices) in data.chunks(block * size).enumerate() {
        let rows = vertices.len() / size;
        // the difference of each vertex from the one before it, byte by byte
        let mut planes = vec![vec![0_u8; rows]; size];
        for (row, vertex) in vertices.chunks_exact(size).enumerate() {
            for (channel, mode) in modes.iter().enumerate() {
                let at = channel * 4..channel * 4 + 4;
                let (now, before): (&[u8], &[u8]) = (&vertex[at.clone()], &last[at.clone()]);
                let zig16 = |i: usize| {
                    let pair = |bytes: &[u8]| u16::from_le_bytes([bytes[i], bytes[i + 1]]);
                    let delta = pair(now).wrapping_sub(pair(before));
                    ((delta << 1) ^ (((delta as i16) >> 15) as u16)).to_le_bytes()
                };
                let delta: [u8; 4] = match mode & 3 {
                    0 => std::array::from_fn(|i| {
                        let delta = now[i].wrapping_sub(before[i]);
                        (delta << 1) ^ (((delta as i8) >> 7) as u8)
                    }),
                    1 => {
                        let ([a, b], [c, d]) = (zig16(0), zig16(2));
                        [a, b, c, d]
                    }
                    _ => {
                        let word =
                            |bytes: &[u8]| u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                        (word(now) ^ word(before))
                            .rotate_left(u32::from(mode >> 4))
                            .to_le_bytes()
                    }
                };
                for (i, byte) in delta.into_iter().enumerate() {
                    planes[at.start + i][row] = byte;
                }
            }
            last.copy_from_slice(vertex);
        }
        let control: Vec<u8> = (0..size)
            .map(
                |plane| match (version, planes[plane].iter().all(|byte| *byte == 0)) {
                    (0, _) => 0,
                    (_, true) => 2,
                    _ => [0, 1, 3][(plane + number) % 3],
                },
            )
            .collect();
        if version != 0 {
            out.extend(
                control
                    .chunks(4)
                    .map(|c| c[0] | c[1] << 2 | c[2] << 4 | c[3] << 6),
            );
        }
        for (plane, control) in planes.iter().zip(control) {
            match (version, control) {
                (0, _) => encode_plane(&mut out, plane, [0, 2, 4, 8]),
                (_, 0) => encode_plane(&mut out, plane, [0, 1, 2, 4]),
                (_, 1) => encode_plane(&mut out, plane, [1, 2, 4, 8]),
                (_, 2) => {}
                _ => out.extend(plane),
            }
        }
        let _ = count;
    }
    let mut tail = data[..size].to_vec();
    if version != 0 {
        tail.extend(&modes);
    }
    let padded = tail.len().max(if version == 0 { 32 } else { 24 });
    out.resize(out.len() + padded - tail.len(), 0);
    out.extend(tail);
    out
}

fn encode_plane(out: &mut Vec<u8>, plane: &[u8], widths: [u8; 4]) {
    let mut plane = plane.to_vec();
    plane.resize(plane.len().next_multiple_of(16), 0);
    let groups = plane.as_chunks::<16>().0;
    let packed: Vec<(usize, Vec<u8>)> = groups
        .iter()
        .map(|group| {
            let ways = widths
                .iter()
                .enumerate()
                .filter_map(|(mode, width)| Some((mode, pack_group(group, *width)?)));
            ways.min_by_key(|(_, bytes)| bytes.len())
                .expect("one of them takes anything")
        })
        .collect();
    let modes: Vec<usize> = packed.iter().map(|(mode, _)| *mode).collect();
    out.extend(modes.chunks(4).map(|modes| {
        let bits = modes
            .iter()
            .enumerate()
            .map(|(at, mode)| (*mode as u8) << (at * 2));
        bits.fold(0, |byte, bits| byte | bits)
    }));
    out.extend(packed.into_iter().flat_map(|(_, bytes)| bytes));
}

fn pack_group(group: &[u8; 16], width: u8) -> Option<Vec<u8>> {
    if width == 0 {
        return group.iter().all(|byte| *byte == 0).then(Vec::new);
    }
    if width == 8 {
        return Some(group.to_vec());
    }
    let most = (1_u8 << width) - 1;
    let mut packed = vec![0_u8; 2 * usize::from(width)];
    let in_byte = 8 / usize::from(width);
    let mut large = Vec::new();
    for (at, byte) in group.iter().enumerate() {
        let place = if width == 1 {
            at % in_byte
        } else {
            in_byte - 1 - at % in_byte
        };
        packed[at / in_byte] |= (*byte).min(most) << (place * usize::from(width));
        if *byte >= most {
            large.push(*byte);
        }
    }
    packed.extend(large);
    Some(packed)
}

pub fn encode_indices(indices: impl Iterator<Item = u32>) -> Vec<u8> {
    let mut out = vec![0xD1];
    let mut last = [0_u32; 2];
    let mut current = 0;
    for index in indices {
        let far = |from: u32| index.wrapping_sub(from) as i32;
        // the other of the two is taken once the one in use is too far
        if far(last[current]).unsigned_abs() >= 30 {
            current ^= 1;
        }
        let delta = far(last[current]);
        let zigzag = (delta << 1) ^ (delta >> 31);
        let mut value = (zigzag as u32) << 1 | current as u32;
        last[current] = index;
        while value > 127 {
            out.push(value as u8 | 128);
            value >>= 7;
        }
        out.push(value as u8);
    }
    out.extend([0; 4]);
    out
}

/// What is in the store isn't in the file.
fn cut_referenced(contents: &mut Contents) {
    fn cut<T>(stream: &mut Vec<T>, ranges: &[(usize, usize)]) {
        let mut at = 0;
        stream.retain(|_| {
            at += 1;
            !ranges
                .iter()
                .any(|(first, count)| (*first..first + count).contains(&(at - 1)))
        });
    }
    let primitives = contents
        .references
        .iter()
        .map(|reference| contents.primitives[reference.primitive as usize]);
    let primitives: Vec<PrimitiveRecord> = primitives.collect();
    let vertices: Vec<_> = primitives
        .iter()
        .map(|p| (p.base_vertex as usize, p.vertex_count as usize))
        .collect();
    cut(&mut contents.positions, &vertices);
    cut(&mut contents.attributes, &vertices);
    cut(&mut contents.weights, &vertices);
    cut(&mut contents.wide_weights, &vertices);
    cut(&mut contents.user_data, &vertices);
    cut(&mut contents.bindings, &vertices);
    let indices = |size| {
        let of_size = primitives.iter().filter(move |p| p.index_size() == size);
        of_size
            .map(|p| (p.first_index as usize, p.index_count as usize))
            .collect::<Vec<_>>()
    };
    let (narrow, wide) = (indices(2), indices(4));
    cut(&mut contents.indices16, &narrow);
    cut(&mut contents.indices32, &wide);
}

/// The block of a primitive for the store.
pub fn block(contents: &Contents, primitive: &PrimitiveRecord) -> Vec<u8> {
    let range = primitive.base_vertex as usize..(primitive.base_vertex + primitive.vertex_count) as usize;
    let mut streams = 0_u32;
    let mut data: Vec<u8> = Vec::new();
    macro_rules! stream {
        ($bit:literal, $field:ident) => {
            if !contents.$field.is_empty() {
                streams |= $bit;
                data.extend_from_slice(bytemuck::cast_slice(&contents.$field[range.clone()]));
            }
        };
    }
    stream!(1, positions);
    stream!(2, attributes);
    stream!(4, weights);
    stream!(8, wide_weights);
    stream!(16, user_data);
    stream!(32, bindings);
    let indices = primitive.first_index as usize..(primitive.first_index + primitive.index_count) as usize;
    match primitive.index_size() {
        2 => data.extend_from_slice(bytemuck::cast_slice(&contents.indices16[indices])),
        4 => data.extend_from_slice(bytemuck::cast_slice(&contents.indices32[indices])),
        _ => {}
    }
    let count = if primitive.is_indexed() {
        primitive.index_count
    } else {
        0
    };
    let head = [streams, primitive.vertex_count, count, primitive.index_size()];
    let mut block = bytemuck::bytes_of(&head).to_vec();
    block.extend(data);
    block
}

/// Moves the primitives to the store: the model refers to their blocks.
pub fn refer(contents: &mut Contents, primitives: &[u32]) -> Vec<Vec<u8>> {
    let blocks = primitives.iter().map(|number| {
        let primitive = contents.primitives[*number as usize];
        let block = block(contents, &primitive);
        let reference = ReferenceRecord {
            primitive: *number,
            reserved: 0,
            block: block_id(&block),
            vertex_count: primitive.vertex_count,
            index_count: if primitive.is_indexed() {
                primitive.index_count
            } else {
                0
            },
        };
        (reference, block)
    });
    let (references, blocks) = blocks.unzip();
    contents.references = references;
    blocks
}

/// The file `geometry.ng3p`. Every other block is packed.
pub fn write_store(blocks: &[Vec<u8>]) -> Vec<u8> {
    let mut sorted: Vec<_> = blocks.iter().map(|block| (block_id(block), block)).collect();
    sorted.sort_unstable();
    sorted.dedup();
    let mut file = vec![0; 32];
    let mut index: Vec<u8> = Vec::new();
    for (at, (id, block)) in sorted.iter().enumerate() {
        let packed = at % 2 == 0;
        let stored = if packed { zstd(block) } else { block.to_vec() };
        index.extend(bytemuck::bytes_of(&[id[0], id[1], file.len() as u64]));
        index.extend(bytemuck::bytes_of(&[
            stored.len() as u32,
            block.len() as u32,
            packed.into(),
            0,
        ]));
        file.extend(stored);
    }
    let place = file.len() as u64;
    file.extend(index);
    let mut head = b"EU7P\x01\0\0\0".to_vec();
    head.extend((sorted.len() as u32).to_le_bytes());
    head.extend([0; 4]);
    head.extend(place.to_le_bytes());
    head.extend([0; 8]);
    file[..32].copy_from_slice(&head);
    file
}

/// Packs a normal, a tangent and the sign of the direction across both.
pub fn pack_frame(normal: Vec3, tangent: Vec3, sign: f32) -> [i16; 4] {
    const LEAST: f32 = 1.0 / 32767.0;
    let normal = normal.normalize_or(Vec3::Z);
    let tangent = (tangent - normal * normal.dot(tangent)).normalize_or(normal.any_orthonormal_vector());
    let turn = Quat::from_mat3(&Mat3::from_cols(tangent, normal.cross(tangent), normal)).normalize();
    let mut turn = if turn.w < 0.0 { -turn } else { turn };
    if turn.w < LEAST {
        // w has the sign, so it may not become 0
        let rest = turn.xyz().normalize() * (1.0 - LEAST * LEAST).sqrt();
        turn = Quat::from_vec4(rest.extend(LEAST));
    }
    if sign < 0.0 {
        turn = -turn;
    }
    turn.to_array()
        .map(|part| (part.clamp(-1.0, 1.0) * 32767.0).round() as i16)
}

/// Packs a turn into eight bytes.
pub fn pack_turn(turn: Quat) -> RotationRecord {
    let parts = turn.normalize().to_array();
    let largest = (0..4)
        .max_by(|a, b| parts[*a].abs().total_cmp(&parts[*b].abs()))
        .unwrap_or(3);
    let sign = parts[largest].signum();
    let mut smaller = (0..4).filter(|part| *part != largest).map(|part| {
        let scaled = parts[part] * sign * std::f32::consts::SQRT_2;
        (scaled.clamp(-1.0, 1.0) * 32767.0).round() as i16
    });
    RotationRecord {
        components: std::array::from_fn(|_| smaller.next().unwrap()),
        largest: largest as u16,
    }
}
