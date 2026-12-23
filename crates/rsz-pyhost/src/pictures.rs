// SPDX-License-Identifier: MPL-2.0
//! The pictures of a host: places in the memory shared with it, given to one picture at a time.

use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use crate::sys::SharedMemory;

/// The longest side of a picture, that of the original's checks.
pub(crate) const LONGEST_SIDE: u32 = 4096;
/// Places are multiples of this: a mapping begins at such a one, and a page of memory is one.
const STEP: usize = 64 << 10;

/// What is free in a stretch of memory: places with their sizes, in their order.
#[derive(Debug)]
struct Free(Vec<(usize, usize)>);

impl Free {
    fn take(&mut self, size: usize) -> Option<usize> {
        // the first which is large enough, so that the front is used again and again and the back never gets memory
        let index = self.0.iter().position(|&(_, free)| free >= size)?;
        let (offset, free) = self.0[index];
        if free == size {
            self.0.remove(index);
        } else {
            self.0[index] = (offset + size, free - size);
        }
        Some(offset)
    }

    fn give_back(&mut self, offset: usize, size: usize) {
        let index = self.0.partition_point(|&(place, _)| place < offset);
        self.0.insert(index, (offset, size));
        if let Some(&(next, more)) = self.0.get(index + 1)
            && offset + size == next
        {
            self.0[index].1 += more;
            self.0.remove(index + 1);
        }
        if let Some(before) = index.checked_sub(1)
            && self.0[before].0 + self.0[before].1 == offset
        {
            self.0[before].1 += self.0[index].1;
            self.0.remove(index);
        }
    }
}

/// The memory of one host.
#[derive(Debug)]
pub(crate) struct Pictures {
    memory: SharedMemory,
    free: Mutex<Free>,
}

impl Pictures {
    pub fn new(memory: SharedMemory) -> Self {
        let len = memory.len() / STEP * STEP;
        Self {
            memory,
            free: Mutex::new(Free(vec![(0, len)])),
        }
    }

    /// A place for a picture of that size, unless it is too large or the memory is full.
    pub fn take(self: &Arc<Self>, width: u32, height: u32) -> Option<Region> {
        if width == 0 || height == 0 || width > LONGEST_SIDE || height > LONGEST_SIDE {
            return None;
        }
        let size = (width as usize * height as usize * 4).next_multiple_of(STEP);
        let offset = self
            .free
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take(size)?;
        let region = Region {
            pictures: Arc::clone(self),
            offset,
            size,
            width,
            height,
        };
        self.memory.provide(offset, size).ok()?;
        Some(region)
    }
}

/// A place for one picture, free again when dropped.
#[derive(Debug)]
pub(crate) struct Region {
    pictures: Arc<Pictures>,
    offset: usize,
    size: usize,
    width: u32,
    height: u32,
}

impl Region {
    pub fn offset(&self) -> u64 {
        self.offset as u64
    }

    pub fn is_for(&self, width: u32, height: u32) -> bool {
        (self.width, self.height) == (width, height)
    }
}

impl Drop for Region {
    fn drop(&mut self) {
        self.pictures
            .free
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .give_back(self.offset, self.size);
    }
}

/// A finished picture: 4 bytes for a pixel (red, green, blue, alpha, not multiplied by it), the top row first.
///
/// It lies in the memory shared with the process which drew it. Take it as a letter and not as a loan: copy it out and
/// let it go, or there will be no room for the next ones.
#[derive(Clone)]
pub struct Picture {
    region: Arc<Region>,
}

impl fmt::Debug for Picture {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Picture({} x {})", self.width(), self.height())
    }
}

impl Picture {
    pub(crate) fn new(region: Region) -> Self {
        Self {
            region: Arc::new(region),
        }
    }

    /// Pixels in a row.
    pub fn width(&self) -> u32 {
        self.region.width
    }

    /// Rows.
    pub fn height(&self) -> u32 {
        self.region.height
    }

    /// Bytes of all the pixels.
    pub fn size(&self) -> usize {
        self.width() as usize * self.height() as usize * 4
    }

    /// Copies the picture, straight from the shared memory, into rows which begin `stride` bytes after one another,
    /// as the memory of a graphics card wants them. `false`, with nothing copied, when they don't fit.
    #[must_use]
    pub fn copy_into(&self, target: &mut [u8], stride: usize) -> bool {
        let (row, height) = (self.width() as usize * 4, self.height() as usize);
        if stride < row || target.len() < stride * (height - 1) + row {
            return false;
        }
        let memory = &self.region.pictures.memory;
        if stride == row {
            memory.read(self.region.offset, &mut target[..row * height]);
        } else {
            for (index, line) in target.chunks_mut(stride).take(height).enumerate() {
                memory.read(self.region.offset + index * row, &mut line[..row]);
            }
        }
        true
    }

    /// The pixels in memory of their own.
    pub fn to_vec(&self) -> Vec<u8> {
        let mut pixels = vec![0; self.size()];
        self.region.pictures.memory.read(self.region.offset, &mut pixels);
        pixels
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn a_picture_is_copied_whole_and_its_place_used_again() {
        let pictures = Arc::new(Pictures::new(SharedMemory::private(8 << 20).unwrap()));
        let region = pictures.take(3, 5).unwrap();
        let first = region.offset;
        // an odd width: rows which don't begin at a word
        let pixels: Vec<u8> = (0..60).collect();
        for (index, row) in pixels.chunks(12).enumerate() {
            assert!(pictures.memory.write(region.offset + index * 12, row));
        }
        let picture = Picture::new(region);
        assert_eq!((picture.width(), picture.height(), picture.size()), (3, 5, 60));
        assert_eq!(picture.to_vec(), pixels);

        let mut wide = vec![9; 16 * 4 + 12];
        assert!(picture.copy_into(&mut wide, 16));
        for (row, line) in wide.chunks(16).enumerate() {
            assert_eq!(line[..12], pixels[row * 12..][..12]);
            assert!(line[12..].iter().all(|&byte| byte == 9));
        }
        assert!(!picture.copy_into(&mut wide, 17));
        assert!(!picture.copy_into(&mut wide, 11));

        let other = pictures.take(3, 5).unwrap();
        assert_ne!(other.offset, first);
        drop(picture);
        assert_eq!(pictures.take(64, 64).unwrap().offset, first);
    }

    #[test]
    fn there_is_no_place_for_what_is_too_large() {
        let pictures = Arc::new(Pictures::new(SharedMemory::private(1 << 20).unwrap()));
        for (width, height) in [
            (0, 4),
            (4, 0),
            (LONGEST_SIDE + 1, 1),
            (1, LONGEST_SIDE + 1),
            (1024, 1024),
            (u32::MAX, u32::MAX),
        ] {
            assert!(pictures.take(width, height).is_none(), "{width} x {height}");
        }
        let whole = pictures.take(512, 512).unwrap();
        assert!(pictures.take(1, 1).is_none());
        drop(whole);
        assert!(pictures.take(512, 512).is_some());
    }

    proptest! {
        #[test]
        fn places_never_overlap_and_all_comes_back(steps in proptest::collection::vec((any::<bool>(), 1_usize..9), 1..60)) {
            let mut free = Free(vec![(0, 32)]);
            let mut taken: Vec<(usize, usize)> = Vec::new();
            for (take, size) in steps {
                if take {
                    if let Some(offset) = free.take(size) {
                        prop_assert!(offset + size <= 32);
                        prop_assert!(taken.iter().all(|&(place, long)| offset + size <= place || place + long <= offset));
                        taken.push((offset, size));
                    }
                } else if !taken.is_empty() {
                    let (offset, size) = taken.swap_remove(size % taken.len());
                    free.give_back(offset, size);
                }
            }
            for (offset, size) in taken {
                free.give_back(offset, size);
            }
            prop_assert_eq!(free.0, vec![(0, 32)]);
        }
    }
}
