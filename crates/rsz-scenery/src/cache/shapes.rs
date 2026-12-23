// SPDX-License-Identifier: MPL-2.0
//! Chunks of triangles and lines as they lie in a cache.
//!
//! Equal vertices are kept once. The numbers of the vertices are written as how far each is behind the first one not seen yet, which
//! makes them small; then the bytes of all numbers of one kind lie together, the lowest ones first. That packs well.

use bytemuck::Zeroable;

use crate::geometry::{MOST_VERTICES, Vertex};

/// The parts of a vertex.
const PARTS: usize = 8;
const WORD: usize = 4;

/// Finds vertices seen before.
struct Seen {
    slots: Vec<u32>,
}

impl Seen {
    const SLOTS: usize = 1 << 18;

    fn new() -> Self {
        Self {
            slots: vec![u32::MAX; Self::SLOTS],
        }
    }

    /// The number of the vertex, which is put to the others if it is a new one.
    fn number(&mut self, vertex: [u32; PARTS], vertices: &mut Vec<[u32; PARTS]>) -> u16 {
        let mut hash = 0_u64;
        for word in vertex {
            hash = (hash ^ u64::from(word))
                .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                .rotate_left(23);
        }
        let mut slot = (hash >> 20) as usize % Self::SLOTS;
        // there are never more than a quarter of the slots in use
        loop {
            match self.slots[slot] {
                u32::MAX => {
                    self.slots[slot] = vertices.len() as u32;
                    vertices.push(vertex);
                    return (vertices.len() - 1) as u16;
                }
                known if vertices[known as usize] == vertex => return known as u16,
                _ => slot = (slot + 1) % Self::SLOTS,
            }
        }
    }
}

/// The bytes of the numbers, all lowest ones first. `parts` numbers belong together.
fn spread(numbers: &[u32], parts: usize, bytes: &mut Vec<u8>) {
    let count = numbers.len() / parts.max(1);
    bytes.reserve(numbers.len() * WORD);
    for part in 0..parts {
        for byte in 0..WORD {
            let of = numbers.iter().skip(part).step_by(parts).take(count);
            bytes.extend(of.map(|number| (number >> (8 * byte)) as u8));
        }
    }
}

/// Puts the numbers together again. The bytes have to be as many as there are.
fn gather(bytes: &[u8], parts: usize, numbers: &mut [u32]) -> Option<()> {
    let count = numbers.len() / parts;
    if bytes.len() != numbers.len() * WORD {
        return None;
    }
    if count == 0 {
        return Some(());
    }
    for (plane, bytes) in bytes.chunks_exact(count).enumerate() {
        let (part, shift) = (plane / WORD, 8 * (plane % WORD));
        for (number, byte) in numbers.iter_mut().skip(part).step_by(parts).zip(bytes) {
            *number |= u32::from(*byte) << shift;
        }
    }
    Some(())
}

/// The content of a chunk of triangles, and how many different vertices it has. `None` for a chunk no reader makes.
pub(super) fn of_triangles(vertices: &[Vertex]) -> Option<(Vec<u8>, usize)> {
    if vertices.len() > MOST_VERTICES || !vertices.len().is_multiple_of(3) {
        return None;
    }
    let (mut seen, mut different) = (Seen::new(), Vec::with_capacity(vertices.len() / 2));
    let words: &[[u32; PARTS]] = bytemuck::cast_slice(vertices);
    let mut behind = Vec::with_capacity(vertices.len());
    for vertex in words {
        let next = different.len() as u16;
        let number = seen.number(*vertex, &mut different);
        behind.push(next - number);
    }
    let mut bytes = Vec::with_capacity(behind.len() * 2 + different.len() * size_of::<Vertex>());
    bytes.extend(behind.iter().map(|behind| *behind as u8));
    bytes.extend(behind.iter().map(|behind| (*behind >> 8) as u8));
    spread(different.as_flattened(), PARTS, &mut bytes);
    Some((bytes, different.len()))
}

/// The size of the content of a chunk with so many different vertices out of so many.
pub(super) fn size_of_triangles(different: usize, vertices: usize) -> usize {
    vertices * 2 + different * size_of::<Vertex>()
}

/// The vertices of a chunk again. `None` if it can't be one.
pub(super) fn to_triangles(bytes: &[u8], different: usize, count: usize) -> Option<Vec<Vertex>> {
    if count > MOST_VERTICES
        || !count.is_multiple_of(3)
        || different > count
        || bytes.len() != size_of_triangles(different, count)
    {
        return None;
    }
    let (low, rest) = bytes.split_at(count);
    let (high, rest) = rest.split_at(count);
    let mut known = vec![Vertex::zeroed(); different];
    gather(rest, PARTS, bytemuck::cast_slice_mut(&mut known))?;
    let finite = |vertex: &Vertex| {
        let numbers = vertex.position.iter().chain(&vertex.normal).chain(&vertex.uv);
        numbers.into_iter().all(|number| number.is_finite())
    };
    if !known.iter().all(finite) {
        return None;
    }
    let mut next = 0_usize;
    let mut vertices = Vec::with_capacity(count);
    for (low, high) in low.iter().zip(high) {
        let behind = usize::from(u16::from_le_bytes([*low, *high]));
        vertices.push(*known.get(next.checked_sub(behind)?)?);
        next += usize::from(behind == 0);
    }
    Some(vertices)
}

/// The content of a chunk of lines.
pub(super) fn of_lines(points: &[[f32; 3]]) -> Option<Vec<u8>> {
    if points.len() > MOST_VERTICES || !points.len().is_multiple_of(2) {
        return None;
    }
    let mut bytes = Vec::new();
    spread(bytemuck::cast_slice(points), 3, &mut bytes);
    Some(bytes)
}

/// The points of a chunk of lines again.
pub(super) fn to_lines(bytes: &[u8], count: usize) -> Option<Vec<[f32; 3]>> {
    if count > MOST_VERTICES || !count.is_multiple_of(2) || bytes.len() != count * 12 {
        return None;
    }
    let mut points = vec![[0.0_f32; 3]; count];
    gather(bytes, 3, bytemuck::cast_slice_mut(&mut points))?;
    let finite = points.iter().flatten().all(|number| number.is_finite());
    finite.then_some(points)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn vertex(seed: u32) -> Vertex {
        let part = |shift: u32| (seed >> shift & 15) as f32 * 0.37 - 1.0;
        Vertex {
            position: [part(0), part(4), part(8)],
            normal: [0.0, 1.0, 0.0],
            uv: [part(2), -0.0],
        }
    }

    proptest! {
        #[test]
        fn chunks_come_back_to_the_bit(seeds in prop::collection::vec(0_u32..4096, 0..60)) {
            let vertices: Vec<Vertex> = seeds.iter().map(|seed| vertex(*seed)).collect();
            let whole = &vertices[..vertices.len() / 3 * 3];
            let (bytes, different) = of_triangles(whole).unwrap();
            prop_assert_eq!(bytes.len(), size_of_triangles(different, whole.len()));
            let back = to_triangles(&bytes, different, whole.len()).unwrap();
            prop_assert_eq!(bytemuck::cast_slice::<_, u8>(&back), bytemuck::cast_slice::<_, u8>(whole));

            let points: Vec<[f32; 3]> = vertices.iter().map(|vertex| vertex.position).collect();
            let pairs = &points[..points.len() / 2 * 2];
            let bytes = of_lines(pairs).unwrap();
            prop_assert_eq!(to_lines(&bytes, pairs.len()).unwrap(), pairs);
        }

        #[test]
        fn no_bytes_do_harm(bytes in prop::collection::vec(any::<u8>(), 0..300), different in 0_usize..12, count in 0_usize..50) {
            to_triangles(&bytes, different, count);
            to_lines(&bytes, count);
        }
    }

    #[test]
    fn a_full_chunk_fits() {
        let mut vertices = vec![Vertex::zeroed(); MOST_VERTICES];
        for (index, vertex) in vertices.iter_mut().enumerate() {
            vertex.position[0] = index as f32;
        }
        let (bytes, different) = of_triangles(&vertices).unwrap();
        assert_eq!(different, MOST_VERTICES);
        assert_eq!(to_triangles(&bytes, different, MOST_VERTICES).unwrap(), vertices);
        vertices.push(Vertex::zeroed());
        assert_eq!(of_triangles(&vertices), None);
        assert_eq!(of_triangles(&vertices[..4]), None);
    }
}
