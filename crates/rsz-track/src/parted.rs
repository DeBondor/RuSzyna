// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/regionrelease.cpp (what is let go of and comes back)
//! A table whose things may be let go of in parts, and come back by themselves when somebody looks at one.
//!
//! The original lets go of the objects of a region and has to refuse when anything left points at one of them. Here the things are found
//! by their numbers only, so a part which was let go of comes back the moment one of them is asked for, just as it was: who asks can't
//! tell. What a part is made of is kept packed in the memory, which is a fraction of what it takes unpacked.
//!
//! A table which was never divided is a plain list.

use std::ops::{Index, IndexMut};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};

use serde::Serialize;
use serde::de::DeserializeOwned;

/// What can be kept in a [`Parted`] table.
pub trait Kept: Clone + Serialize + DeserializeOwned {
    /// Makes the things of a part which came back share what they shared before: names, mostly.
    fn share(_things: &mut [Self]) {}
}

/// A part packed: how long it is unpacked, and its bytes.
#[derive(Debug)]
struct Packed {
    length: usize,
    bytes: Vec<u8>,
}

impl Packed {
    fn of<T: Kept>(things: &[T]) -> Option<Self> {
        let plain = postcard::to_stdvec(things).ok()?;
        Some(Self {
            length: plain.len(),
            bytes: lz4_flex::compress(&plain),
        })
    }

    fn open<T: Kept>(&self) -> Vec<T> {
        let plain = lz4_flex::decompress(&self.bytes, self.length);
        let things = plain
            .ok()
            .and_then(|plain| postcard::from_bytes::<Vec<T>>(&plain).ok());
        // it was packed by this very program a while ago, and never left the memory
        let mut things = things.expect("a part of a table is as it was packed");
        T::share(&mut things);
        things.shrink_to_fit();
        things
    }
}

/// A part of the table.
#[derive(Debug)]
struct Part<T> {
    /// The things, while they are here.
    here: OnceLock<Arc<Vec<T>>>,
    /// As they are now. Nothing while one of them was changed since.
    packed: Option<Arc<Packed>>,
    /// Somebody asked for one of them since the last look.
    asked: AtomicBool,
}

impl<T> Clone for Part<T> {
    fn clone(&self) -> Self {
        Self {
            here: self.here.clone(),
            packed: self.packed.clone(),
            asked: AtomicBool::new(self.asked.load(Relaxed)),
        }
    }
}

impl<T: Kept> Part<T> {
    fn things(&self) -> &Arc<Vec<T>> {
        if !self.asked.load(Relaxed) {
            self.asked.store(true, Relaxed);
        }
        self.here.get_or_init(|| {
            // it is always one or the other
            let packed = self.packed.as_ref().map(|packed| packed.open());
            Arc::new(packed.unwrap_or_default())
        })
    }

    fn things_mut(&mut self) -> &mut Vec<T> {
        self.things();
        self.packed = None;
        Arc::make_mut(self.here.get_mut().expect("it was asked for just now"))
    }

    fn pack(&mut self) -> bool {
        if self.packed.is_none() {
            self.packed = self
                .here
                .get()
                .and_then(|things| Packed::of(things))
                .map(Arc::new);
        }
        self.packed.is_some()
    }
}

#[derive(Clone, Debug)]
struct Parts<T> {
    /// The part of each thing, and its place in it.
    slots: Arc<[(u32, u32)]>,
    parts: Vec<Part<T>>,
}

/// A table of things by their numbers; see the [module](self).
#[derive(Clone, Debug)]
pub struct Parted<T> {
    /// All of them, or those added after it was divided.
    list: Vec<T>,
    divided: Option<Parts<T>>,
}

impl<T> Default for Parted<T> {
    fn default() -> Self {
        Self {
            list: Vec::new(),
            divided: None,
        }
    }
}

/// How much of a table is here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Presence {
    /// Its parts.
    pub parts: usize,
    /// Those of them which are let go of.
    pub released: usize,
    /// The bytes all the packed parts take.
    pub packed: usize,
}

impl<T> From<Vec<T>> for Parted<T> {
    fn from(list: Vec<T>) -> Self {
        Self { list, divided: None }
    }
}

impl<T: Kept> Parted<T> {
    fn divided_count(&self) -> usize {
        self.divided.as_ref().map_or(0, |divided| divided.slots.len())
    }

    /// How many there are.
    pub fn len(&self) -> usize {
        self.divided_count() + self.list.len()
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// One of them.
    #[inline]
    pub fn get(&self, index: usize) -> Option<&T> {
        let Some(divided) = &self.divided else {
            return self.list.get(index);
        };
        match divided.slots.get(index) {
            Some((part, place)) => divided.parts[*part as usize].things().get(*place as usize),
            None => self.list.get(index - divided.slots.len()),
        }
    }

    /// One of them, to be changed. Its part is packed anew when it goes.
    pub fn get_mut(&mut self, index: usize) -> Option<&mut T> {
        let Some(divided) = &mut self.divided else {
            return self.list.get_mut(index);
        };
        match divided.slots.get(index) {
            Some((part, place)) => divided.parts[*part as usize]
                .things_mut()
                .get_mut(*place as usize),
            None => self.list.get_mut(index - divided.slots.len()),
        }
    }

    /// The first one.
    pub fn first(&self) -> Option<&T> {
        self.get(0)
    }

    /// All of them in the order of their numbers. Brings back every part.
    pub fn iter(&self) -> Iter<'_, T> {
        Iter { table: self, next: 0 }
    }

    pub(crate) fn push(&mut self, thing: T) {
        self.list.push(thing);
    }

    /// Takes the last one out. Those which were there when it was divided stay.
    pub(crate) fn pop(&mut self) -> Option<T> {
        self.list.pop()
    }

    /// Divides what is there into parts: `part_of` gives the number of the part of each thing. All of them are here at first.
    pub fn divide(&mut self, count: usize, part_of: impl Fn(usize, &T) -> usize) {
        if self.divided.is_some() {
            return;
        }
        let mut parts: Vec<Vec<T>> = (0..count).map(|_| Vec::new()).collect();
        let mut slots = Vec::with_capacity(self.list.len());
        for (index, thing) in std::mem::take(&mut self.list).into_iter().enumerate() {
            let part = part_of(index, &thing).min(count.saturating_sub(1));
            slots.push((part as u32, parts[part].len() as u32));
            parts[part].push(thing);
        }
        let part = |mut things: Vec<T>| {
            things.shrink_to_fit();
            Part {
                here: OnceLock::from(Arc::new(things)),
                packed: None,
                asked: AtomicBool::new(false),
            }
        };
        self.divided = Some(Parts {
            slots: slots.into(),
            parts: parts.into_iter().map(part).collect(),
        });
    }

    /// Whether it was divided.
    pub fn is_divided(&self) -> bool {
        self.divided.is_some()
    }

    fn part(&self, part: usize) -> Option<&Part<T>> {
        self.divided.as_ref()?.parts.get(part)
    }

    /// Whether a part is here.
    pub fn is_here(&self, part: usize) -> bool {
        self.part(part).is_none_or(|part| part.here.get().is_some())
    }

    /// Brings a part back before anybody asks for it. It doesn't count as asked for.
    pub fn bring(&self, part: usize) {
        if let Some(part) = self.part(part).filter(|part| part.here.get().is_none()) {
            let asked = part.asked.load(Relaxed);
            part.things();
            part.asked.store(asked, Relaxed);
        }
    }

    /// Whether anybody asked for a thing of a part since this was called last.
    pub fn take_asked(&mut self, part: usize) -> bool {
        self.part(part)
            .is_some_and(|part| part.asked.swap(false, Relaxed))
    }

    /// Lets go of a part. False when it was gone already, or there is no such part.
    pub fn release(&mut self, part: usize) -> bool {
        let Some(part) = self
            .divided
            .as_mut()
            .and_then(|divided| divided.parts.get_mut(part))
        else {
            return false;
        };
        part.here.get().is_some() && part.pack() && part.here.take().is_some()
    }

    /// How much of it is here.
    pub fn presence(&self) -> Presence {
        let parts = self.divided.iter().flat_map(|divided| &divided.parts);
        parts.fold(Presence::default(), |sum, part| Presence {
            parts: sum.parts + 1,
            released: sum.released + usize::from(part.here.get().is_none()),
            packed: sum.packed + part.packed.as_ref().map_or(0, |packed| packed.bytes.len()),
        })
    }
}

impl<T: Kept> Index<usize> for Parted<T> {
    type Output = T;
    fn index(&self, index: usize) -> &T {
        match self.get(index) {
            Some(thing) => thing,
            None => panic!("there are {} things, not one with the number {index}", self.len()),
        }
    }
}

impl<T: Kept> IndexMut<usize> for Parted<T> {
    fn index_mut(&mut self, index: usize) -> &mut T {
        let count = self.len();
        match self.get_mut(index) {
            Some(thing) => thing,
            None => panic!("there are {count} things, not one with the number {index}"),
        }
    }
}

/// The things of a [`Parted`] table one after the other.
#[derive(Debug)]
pub struct Iter<'a, T> {
    table: &'a Parted<T>,
    next: usize,
}

impl<T> Clone for Iter<'_, T> {
    fn clone(&self) -> Self {
        Self {
            table: self.table,
            next: self.next,
        }
    }
}

impl<'a, T: Kept> Iterator for Iter<'a, T> {
    type Item = &'a T;

    fn next(&mut self) -> Option<&'a T> {
        let thing = self.table.get(self.next)?;
        self.next += 1;
        Some(thing)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let left = self.table.len() - self.next;
        (left, Some(left))
    }
}

impl<T: Kept> ExactSizeIterator for Iter<'_, T> {}

impl<'a, T: Kept> IntoIterator for &'a Parted<T> {
    type Item = &'a T;
    type IntoIter = Iter<'a, T>;
    fn into_iter(self) -> Iter<'a, T> {
        self.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    impl Kept for u64 {}
    impl Kept for (f64, Option<String>) {}

    fn table(count: u64, parts: usize) -> Parted<u64> {
        let mut table = Parted::default();
        (0..count).for_each(|number| table.push(number * 10));
        table.divide(parts, |index, _| index % parts);
        table
    }

    #[test]
    fn a_part_comes_back_when_it_is_asked_for() {
        let mut table = table(10, 3);
        assert!(table.release(1) && !table.is_here(1) && table.is_here(0));
        assert!(!table.release(1) && !table.release(7));
        assert!(!table.take_asked(1));
        assert_eq!((table[4], table.get(10), table.len()), (40, None, 10));
        assert!(table.is_here(1) && table.take_asked(1) && !table.take_asked(1));
        // what is brought beforehand isn't asked for
        table.release(1);
        table.bring(1);
        assert!(table.is_here(1) && !table.take_asked(1));
        assert_eq!(table.iter().copied().sum::<u64>(), 450);
    }

    #[test]
    fn what_was_changed_comes_back_changed_and_only_here() {
        let mut table = table(10, 3);
        (0..3).for_each(|part| assert!(table.release(part)));
        let other = table.clone();
        table[4] = 7;
        assert!(table.release(1));
        assert_eq!((table[4], table[1], other[4]), (7, 10, 40));
        assert_eq!(table.presence().released, 2);
        assert!(table.presence().packed > 0);
    }

    #[test]
    fn what_is_added_later_is_of_no_part() {
        let mut table = table(4, 2);
        (0..2).for_each(|part| assert!(table.release(part)));
        table.push(99);
        assert_eq!((table.len(), table[4], table.presence().released), (5, 99, 2));
        assert_eq!((table.pop(), table.pop(), table.len()), (Some(99), None, 4));
    }

    #[test]
    fn a_table_never_divided_is_a_list() {
        let mut table: Parted<u64> = Parted::default();
        assert!(table.is_empty() && table.first().is_none());
        table.push(5);
        assert!(!table.release(0) && table.is_here(0) && !table.is_divided());
        assert_eq!((table.first(), table.presence()), (Some(&5), Presence::default()));
    }

    #[test]
    fn several_threads_bring_the_same_part() {
        let mut table = table(300, 3);
        (0..3).for_each(|part| assert!(table.release(part)));
        let sums: Vec<u64> = std::thread::scope(|scope| {
            let threads: Vec<_> = (0..4)
                .map(|_| scope.spawn(|| table.iter().sum::<u64>()))
                .collect();
            threads
                .into_iter()
                .filter_map(|thread| thread.join().ok())
                .collect()
        });
        assert_eq!(sums, [448_500; 4]);
    }

    proptest! {
        /// Whatever is changed, let go of and looked at, a divided table is as a plain list, to the last bit.
        #[test]
        fn a_divided_table_is_as_a_list(
            things in proptest::collection::vec((any::<u64>(), any::<Option<String>>()), 1..40),
            parts in 1_usize..6,
            acts in proptest::collection::vec((0_u8..4, any::<usize>(), any::<u64>()), 0..60),
        ) {
            let bits = |thing: &(f64, Option<String>)| (thing.0.to_bits(), thing.1.clone());
            let mut list: Vec<(f64, Option<String>)> =
                things.into_iter().map(|(number, name)| (f64::from_bits(number), name)).collect();
            let mut table = Parted::default();
            list.iter().for_each(|thing| table.push(thing.clone()));
            table.divide(parts, |index, _| index * 7 % parts);
            for (act, index, value) in acts {
                let index = index % list.len();
                match act {
                    0 => {
                        list[index].0 = f64::from_bits(value);
                        table[index].0 = f64::from_bits(value);
                    }
                    1 => {
                        table.release(index % parts);
                    }
                    2 => {
                        list.push((1.5, None));
                        table.push((1.5, None));
                    }
                    _ => prop_assert_eq!(bits(&table[index]), bits(&list[index])),
                }
            }
            let (all, expected): (Vec<_>, Vec<_>) = (table.iter().map(bits).collect(), list.iter().map(bits).collect());
            prop_assert_eq!(all, expected);
        }
    }
}
