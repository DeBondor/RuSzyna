// SPDX-License-Identifier: MPL-2.0
//! What the buffer stops are found by: the tracks which name some, and the models which may be some.

use std::sync::Arc;

use rsz_scenery::{Entry, Item};
use rsz_text::Location;

/// What is kept of the entries of a scenery for its buffer stops. A scenery has tens of thousands of tracks, and next to none names a stop.
#[derive(Debug, Default)]
pub(crate) struct Stops {
    tracks: usize,
    /// The tracks which name stops, by their numbers.
    named: Vec<(usize, Entry)>,
    models: Vec<Entry>,
}

impl Stops {
    /// The next track of the scenery.
    pub(crate) fn track(&mut self, entry: &Entry) {
        if let Item::Track(track) = &entry.item
            && track.buffer_stops.iter().any(Option::is_some)
        {
            self.named.push((self.tracks, entry.clone()));
        }
        self.tracks += 1;
    }

    /// A model which may be a stop.
    pub(crate) fn model(&mut self, entry: &Entry) {
        self.models.push(entry.clone());
    }

    /// The entries again: all tracks by their numbers, of which those which name nothing are empty, and the models.
    pub(crate) fn entries(&self) -> Vec<Entry> {
        let empty = Entry {
            at: Location::new(Arc::from(""), 0),
            from: Default::default(),
            template: None,
            group: None,
            item: Item::Track(Box::default()),
        };
        let mut all = vec![empty; self.tracks];
        for (number, entry) in &self.named {
            all[*number] = entry.clone();
        }
        all.extend(self.models.iter().cloned());
        all
    }
}
