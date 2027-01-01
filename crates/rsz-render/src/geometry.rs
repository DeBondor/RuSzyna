// SPDX-License-Identifier: MPL-2.0
//! The corners and triangles of all models in a few large buffers.
//!
//! With buffers of their own each model has to be bound before it is drawn, and wgpu looks at each of them again in every list of commands and
//! in every submission. Out of the same buffers the card draws any number of models with one command.

use crate::gpu::Gpu;
use crate::memory::Full;
use crate::mesh::GpuVertex;

/// Corners of the first page. Each further one has twice as many as the last, up to the most: a small scenery takes little memory, and a large one
/// has few pages.
const FIRST: u32 = 1 << 18;
const MOST: u32 = 1 << 21;
/// Indices for each corner. The models of the installation have 2.3.
const INDICES: u32 = 3;

/// Which numbers of a buffer are free: the first ones and how many, in their order, never two which touch.
#[derive(Debug)]
pub(crate) struct Room {
    size: u32,
    free: Vec<(u32, u32)>,
}

impl Room {
    pub fn new(size: u32) -> Self {
        let mut room = Self {
            size: 0,
            free: Vec::new(),
        };
        room.grow(size);
        room
    }

    /// How many numbers there are, free or not.
    pub fn size(&self) -> u32 {
        self.size
    }

    /// Adds so many at the end.
    pub fn grow(&mut self, count: u32) {
        self.give(self.size, count);
        self.size += count;
    }

    /// The place for so many, if there is one.
    pub fn find(&self, count: u32) -> Option<usize> {
        self.free.iter().position(|(_, free)| *free >= count)
    }

    pub fn take(&mut self, place: usize, count: u32) -> u32 {
        let (first, free) = &mut self.free[place];
        let taken = *first;
        *first += count;
        *free -= count;
        if *free == 0 {
            self.free.remove(place);
        }
        taken
    }

    pub fn give(&mut self, first: u32, count: u32) {
        if count == 0 {
            return;
        }
        let next = self.free.partition_point(|(other, _)| *other < first);
        self.free.insert(next, (first, count));
        for place in [next + 1, next] {
            if let Some(before) = place.checked_sub(1)
                && let Some(&(from, more)) = self.free.get(place)
                && self.free[before].0 + self.free[before].1 == from
            {
                self.free[before].1 += more;
                self.free.remove(place);
            }
        }
    }

    fn is_empty(&self) -> bool {
        self.free == [(0, self.size)]
    }
}

/// Buffers with the models in them.
#[derive(Debug)]
pub(crate) struct Page {
    pub vertices: wgpu::Buffer,
    /// The places of the corners alone, for pictures of the depth: the card reads a third of the bytes there.
    pub places: wgpu::Buffer,
    pub indices: wgpu::Buffer,
    corners: Room,
    numbers: Room,
}

/// Where a model is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    pub page: u32,
    /// Its first corner in the page, and how many it has.
    pub first_corner: u32,
    corners: u32,
    /// The same of its indices, which count the corners from its first one.
    pub first_index: u32,
    indices: u32,
}

/// All pages.
#[derive(Debug, Default)]
pub(crate) struct Geometry {
    pages: Vec<Option<Page>>,
}

impl Geometry {
    /// A page by its number.
    pub fn page(&self, number: u32) -> Option<&Page> {
        self.pages.get(number as usize)?.as_ref()
    }

    /// Makes room for a model.
    pub fn take(&mut self, gpu: &Gpu, corners: u32, indices: u32) -> Result<Place, Full> {
        for (number, page) in self.pages.iter_mut().enumerate() {
            if let Some(page) = page
                && let (Some(corner), Some(index)) = (page.corners.find(corners), page.numbers.find(indices))
            {
                return Ok(page.hold(number as u32, (corner, corners), (index, indices)));
            }
        }
        let there = self.pages.iter().flatten().count() as u32;
        let size = FIRST.checked_shl(there).unwrap_or(MOST).clamp(FIRST, MOST);
        // no buffer may be larger than the card takes: a model which fits at all has a page of its own then
        let most = gpu.device.limits().max_buffer_size;
        let held = |count: u32, bytes: usize| (count as u64).min(most / bytes as u64) as u32;
        let size = held(size, size_of::<GpuVertex>()).max(corners);
        let numbers = held(size.saturating_mul(INDICES), size_of::<u32>()).max(indices);
        let mut page = Page::new(gpu, size, numbers)?;
        let free = self.pages.iter().position(Option::is_none);
        let number = free.unwrap_or(self.pages.len());
        let place = page.hold(number as u32, (0, corners), (0, indices));
        match self.pages.get_mut(number) {
            Some(slot) => *slot = Some(page),
            None => self.pages.push(Some(page)),
        }
        Ok(place)
    }

    /// A model has gone. What was drawn of it is drawn before anything else is written to its place.
    pub fn give(&mut self, place: Place) {
        let Some(slot) = self.pages.get_mut(place.page as usize) else {
            return;
        };
        let Some(page) = slot else { return };
        page.corners.give(place.first_corner, place.corners);
        page.numbers.give(place.first_index, place.indices);
        if page.corners.is_empty() && page.numbers.is_empty() {
            *slot = None;
        }
    }
}

impl Place {
    /// How many corners there are.
    pub fn corners(&self) -> u32 {
        self.corners
    }
}

impl Page {
    fn new(gpu: &Gpu, corners: u32, indices: u32) -> Result<Self, Full> {
        gpu.roomy(|device| {
            let buffer = |label, count: u32, bytes: usize, usage| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some(label),
                    size: u64::from(count.max(1)) * bytes as u64,
                    usage: usage | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            };
            let (vertex, index) = (wgpu::BufferUsages::VERTEX, wgpu::BufferUsages::INDEX);
            // the structures for rays are made of them
            let (read, built) = if gpu.rays().is_there() {
                (wgpu::BufferUsages::STORAGE, wgpu::BufferUsages::BLAS_INPUT)
            } else {
                (wgpu::BufferUsages::empty(), wgpu::BufferUsages::empty())
            };
            Self {
                vertices: buffer("corners", corners, size_of::<GpuVertex>(), vertex | read),
                places: buffer(
                    "places of corners",
                    corners,
                    size_of::<[f32; 3]>(),
                    vertex | built,
                ),
                indices: buffer("indices", indices, size_of::<u32>(), index | read | built),
                corners: Room::new(corners.max(1)),
                numbers: Room::new(indices.max(1)),
            }
        })
    }

    fn hold(&mut self, page: u32, corners: (usize, u32), indices: (usize, u32)) -> Place {
        Place {
            page,
            first_corner: self.corners.take(corners.0, corners.1),
            corners: corners.1,
            first_index: self.numbers.take(indices.0, indices.1),
            indices: indices.1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn what_is_given_back_grows_together() {
        let mut room = Room::new(100);
        let take = |room: &mut Room, count| room.find(count).map(|place| room.take(place, count));
        let parts: Vec<_> = [30, 30, 40].map(|count| take(&mut room, count)).into();
        assert_eq!(parts, [Some(0), Some(30), Some(60)]);
        assert_eq!(take(&mut room, 1), None);
        room.give(0, 30);
        room.give(60, 40);
        assert_eq!(room.free, [(0, 30), (60, 40)]);
        assert_eq!(take(&mut room, 41), None);
        room.give(30, 30);
        assert!(room.is_empty());
    }

    proptest! {
        #[test]
        fn no_two_have_the_same_place(sizes in prop::collection::vec((1_u32..50, any::<bool>()), 1..80)) {
            let mut room = Room::new(400);
            let mut held: Vec<(u32, u32)> = Vec::new();
            for (count, goes) in sizes {
                if goes && !held.is_empty() {
                    let (first, count) = held.swap_remove(count as usize % held.len());
                    room.give(first, count);
                } else if let Some(place) = room.find(count) {
                    held.push((room.take(place, count), count));
                }
                let mut all: Vec<_> = held.iter().chain(&room.free).copied().collect();
                all.sort_unstable();
                let mut next = 0;
                for (first, count) in all {
                    prop_assert_eq!(first, next);
                    next += count;
                }
                prop_assert_eq!(next, 400);
                let gaps = room.free.windows(2).all(|pair| pair[0].0 + pair[0].1 < pair[1].0);
                prop_assert!(gaps, "{:?}", room.free);
            }
        }
    }
}
