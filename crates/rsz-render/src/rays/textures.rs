// SPDX-License-Identifier: MPL-2.0
//! The list of textures the rays take one out of: a program can't be given another one for each thing a ray meets.

use rustc_hash::FxHashMap;

use super::support::TEXTURES;
use crate::ids::TextureId;
use crate::resources::Resources;

/// What nothing had for so many frames leaves the list (`texture_lifetime`).
const LIFETIME: u64 = 600;

#[derive(Debug)]
struct Entry {
    id: TextureId,
    generation: u32,
    view: wgpu::TextureView,
    seen: u64,
}

/// Which texture is where in the list. The first place is a white one.
#[derive(Debug)]
pub(super) struct Textures {
    white: wgpu::TextureView,
    places: FxHashMap<TextureId, u32>,
    entries: Vec<Option<Entry>>,
    free: Vec<u32>,
    changed: bool,
}

impl Textures {
    pub fn new(white: wgpu::TextureView) -> Self {
        Self {
            white,
            places: FxHashMap::default(),
            entries: Vec::new(),
            free: Vec::new(),
            changed: true,
        }
    }

    /// The place of a texture, and whether it ends at its edges. Without one that is there: the white one, as for all which find no place.
    pub fn place(&mut self, resources: &Resources, id: TextureId, frame: u64) -> (u32, [bool; 2]) {
        let Some((slot, view)) = resources
            .textures
            .get(id)
            .and_then(|slot| Some((slot, slot.view()?)))
        else {
            return (0, [false; 2]);
        };
        let ends = [slot.traits.clamp_u, slot.traits.clamp_v];
        let entry = Entry {
            id,
            generation: slot.generation,
            view: view.clone(),
            seen: frame,
        };
        if let Some(&place) = self.places.get(&id) {
            if let Some(there) = &mut self.entries[place as usize - 1] {
                self.changed |= there.generation != entry.generation;
                *there = entry;
            }
            return (place, ends);
        }
        let place = match self.free.pop() {
            Some(place) => place,
            None if self.entries.len() + 1 < TEXTURES as usize => {
                self.entries.push(None);
                self.entries.len() as u32
            }
            None => return (0, ends),
        };
        self.entries[place as usize - 1] = Some(entry);
        self.places.insert(id, place);
        self.changed = true;
        (place, ends)
    }

    /// Lets go of what wasn't met for long and of what the card no longer holds: in the list it would stay there.
    pub fn sweep(&mut self, resources: &Resources, frame: u64) {
        for (index, slot) in self.entries.iter_mut().enumerate() {
            let goes = slot.as_ref().is_some_and(|entry| {
                let now = resources.textures.get(entry.id);
                entry.seen + LIFETIME < frame || now.is_none_or(|now| now.generation != entry.generation)
            });
            if goes && let Some(entry) = slot.take() {
                self.places.remove(&entry.id);
                self.free.push(index as u32 + 1);
                self.changed = true;
            }
        }
    }

    /// Whether the list is another one since this was asked last.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// All of them in their places.
    pub fn views(&self) -> Vec<&wgpu::TextureView> {
        let others = self
            .entries
            .iter()
            .map(|entry| entry.as_ref().map_or(&self.white, |entry| &entry.view));
        std::iter::once(&self.white).chain(others).collect()
    }
}
