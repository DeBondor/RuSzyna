// SPDX-License-Identifier: MPL-2.0
//! Memory seen by two processes. The other one may change it at any moment, so nobody ever gets a reference into it:
//! bytes are copied in and out, in whole words, by atomic loads and stores.

use std::ptr::NonNull;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};

/// A piece of memory mapped into this process and into another.
#[derive(Debug)]
pub(crate) struct SharedMemory {
    base: NonNull<u8>,
    len: usize,
}

// SAFETY: the pointer is to a mapping which lives as long as the value, and it is only used by atomic loads and stores.
unsafe impl Send for SharedMemory {}
// SAFETY: as above.
unsafe impl Sync for SharedMemory {}

impl SharedMemory {
    /// # Safety
    /// `base` points to a mapping of `len` bytes, aligned to 8, made by the platform; the value owns it from now on.
    pub(super) unsafe fn from_mapping(base: NonNull<u8>, len: usize) -> Self {
        Self { base, len }
    }

    #[cfg(windows)]
    pub(super) fn base(&self) -> NonNull<u8> {
        self.base
    }

    /// The bytes of the mapping, whether or not there is memory behind all of them yet.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether `size` bytes from `offset` on are inside.
    pub fn holds(&self, offset: usize, size: usize) -> bool {
        offset.checked_add(size).is_some_and(|end| end <= self.len)
    }

    /// The place, and how many bytes from there it takes to a word.
    fn at(&self, offset: usize, size: usize) -> (*mut u8, usize) {
        assert!(self.holds(offset, size), "a picture outside of the shared memory");
        // SAFETY: inside of the mapping, as just checked.
        let place = unsafe { self.base.as_ptr().add(offset) };
        (place, place.addr().wrapping_neg() % 8)
    }

    /// Copies out what is there. The place must have been [`provide`](Self::provide)d by this process; the one which
    /// owns the memory keeps account of that.
    ///
    /// # Panics
    /// When the place isn't inside: the offsets are ours, never of the other process.
    pub fn read(&self, offset: usize, into: &mut [u8]) {
        let (mut from, odd) = self.at(offset, into.len());
        let (odd, rest) = into.split_at_mut(odd.min(into.len()));
        for byte in odd {
            // SAFETY: inside, as the parts together are as long as the whole; atomic, since the other process may be
            // writing. After the last byte the pointer is at most one past the end.
            unsafe {
                *byte = AtomicU8::from_ptr(from).load(Ordering::Relaxed);
                from = from.add(1);
            }
        }
        let (words, rest) = rest.as_chunks_mut::<8>();
        for word in words {
            // SAFETY: as above, and aligned after the odd bytes.
            unsafe {
                *word = AtomicU64::from_ptr(from.cast())
                    .load(Ordering::Relaxed)
                    .to_ne_bytes();
                from = from.add(8);
            }
        }
        for byte in rest {
            // SAFETY: as above.
            unsafe {
                *byte = AtomicU8::from_ptr(from).load(Ordering::Relaxed);
                from = from.add(1);
            }
        }
    }

    /// Copies bytes in, `false` when they don't fit.
    pub fn write(&self, offset: usize, bytes: &[u8]) -> bool {
        if !self.holds(offset, bytes.len()) {
            return false;
        }
        let (mut to, odd) = self.at(offset, bytes.len());
        let (odd, rest) = bytes.split_at(odd.min(bytes.len()));
        for &byte in odd {
            // SAFETY: inside, as just checked; atomic, since the other process may be reading. After the last byte
            // the pointer is at most one past the end.
            unsafe {
                AtomicU8::from_ptr(to).store(byte, Ordering::Relaxed);
                to = to.add(1);
            }
        }
        let (words, rest) = rest.as_chunks::<8>();
        for word in words {
            // SAFETY: as above, and aligned after the odd bytes.
            unsafe {
                AtomicU64::from_ptr(to.cast()).store(u64::from_ne_bytes(*word), Ordering::Relaxed);
                to = to.add(8);
            }
        }
        for &byte in rest {
            // SAFETY: as above.
            unsafe {
                AtomicU8::from_ptr(to).store(byte, Ordering::Relaxed);
                to = to.add(1);
            }
        }
        true
    }
}

impl Drop for SharedMemory {
    fn drop(&mut self) {
        super::platform::unmap(self.base, self.len);
    }
}
