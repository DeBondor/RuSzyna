// SPDX-License-Identifier: MPL-2.0
//! Memory seen by two processes. The other one may change it at any moment, so nobody ever gets a reference into it: bytes are
//! copied in and out, in whole words, by atomic loads and stores.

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

    /// Copies out what is there. The place must have been [`provide`](Self::provide)d by this process; the one which owns
    /// the memory keeps account of that.
    ///
    /// # Panics
    /// When the place isn't inside: the offsets are ours, never of the other process.
    pub fn read(&self, offset: usize, into: &mut [u8]) {
        assert!(self.holds(offset, into.len()), "a picture outside of the shared memory");
        // SAFETY: inside of the mapping, as just checked.
        let mut from = unsafe { self.base.as_ptr().add(offset) };
        let mut words = into.chunks_exact_mut(8);
        if from.addr().is_multiple_of(8) {
            for word in &mut words {
                // SAFETY: inside and aligned; atomic, since the other process may be writing.
                let value = unsafe { AtomicU64::from_ptr(from.cast()) }.load(Ordering::Relaxed);
                word.copy_from_slice(&value.to_ne_bytes());
                // SAFETY: at most one past the end.
                from = unsafe { from.add(8) };
            }
            for byte in words.into_remainder() {
                // SAFETY: as above.
                *byte = unsafe { AtomicU8::from_ptr(from) }.load(Ordering::Relaxed);
                // SAFETY: as above.
                from = unsafe { from.add(1) };
            }
        } else {
            for byte in into {
                // SAFETY: as above.
                *byte = unsafe { AtomicU8::from_ptr(from) }.load(Ordering::Relaxed);
                // SAFETY: as above.
                from = unsafe { from.add(1) };
            }
        }
    }

    /// Copies bytes in, `false` when they don't fit.
    pub fn write(&self, offset: usize, bytes: &[u8]) -> bool {
        if !self.holds(offset, bytes.len()) {
            return false;
        }
        // SAFETY: inside of the mapping, as just checked.
        let mut to = unsafe { self.base.as_ptr().add(offset) };
        let mut rest = bytes;
        if to.addr().is_multiple_of(8) {
            while let Some((word, more)) = rest.split_first_chunk::<8>() {
                // SAFETY: inside and aligned; atomic, since the other process may be reading.
                unsafe { AtomicU64::from_ptr(to.cast()) }.store(u64::from_ne_bytes(*word), Ordering::Relaxed);
                // SAFETY: at most one past the end.
                to = unsafe { to.add(8) };
                rest = more;
            }
        }
        for &byte in rest {
            // SAFETY: as above.
            unsafe { AtomicU8::from_ptr(to) }.store(byte, Ordering::Relaxed);
            // SAFETY: as above.
            to = unsafe { to.add(1) };
        }
        true
    }
}

impl Drop for SharedMemory {
    fn drop(&mut self) {
        super::platform::unmap(self.base, self.len);
    }
}
